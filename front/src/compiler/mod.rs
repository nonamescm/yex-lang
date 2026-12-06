use std::{borrow::Borrow, collections::HashMap};

use vm::{
    Bytecode, EnvTable, Fn, FnKind, List, OpCode, OpCodeMetadata, Symbol, Value, YexModule,
    gc::GcRef,
};

use crate::parser::ast::{
    BinOp, Bind, DefBind, Expr, ExprKind, Lambda, LetBind, Literal, Location, MatchArm, Pattern,
    Stmt, StmtKind, VarDecl,
};

#[derive(Default)]
struct Scope {
    opcodes: Vec<OpCodeMetadata>,
    locals: HashMap<Symbol, usize>,
}

impl Scope {
    pub fn new() -> Self {
        Self::default()
    }
}

#[derive(Default)]
pub struct Compiler {
    scope_stack: Vec<Scope>,
    constants: Vec<Value>,
    unique_counter: usize,
}

impl Compiler {
    #[must_use]
    pub fn new() -> Self {
        Compiler::default()
    }

    #[must_use]
    pub fn with_constants(constants: Vec<Value>) -> Self {
        Self {
            constants,
            ..Default::default()
        }
    }

    #[must_use]
    /// # Panics
    /// Only panics on compiler failure
    pub fn compile_expr(mut self, expr: &Expr) -> (Bytecode, Vec<Value>) {
        self.scope_stack.push(Scope::new());
        self.expr(expr);
        (
            GcRef::from_vec(self.scope_stack.pop().unwrap().opcodes),
            self.constants,
        )
    }

    fn scope_mut(&mut self) -> &mut Scope {
        self.scope_stack.last_mut().unwrap()
    }

    fn scope(&self) -> &Scope {
        self.scope_stack.last().unwrap()
    }

    fn emit_op(&mut self, op: OpCode, loc: &Location) {
        self.scope_mut().opcodes.push(OpCodeMetadata {
            opcode: op,
            line: u16::try_from(loc.line).unwrap(),
            column: u16::try_from(loc.column).unwrap(),
        });
    }

    fn emit_ops(&mut self, ops: &[OpCode], node: &Location) {
        for op in ops {
            self.emit_op(*op, node);
        }
    }

    fn emit_lit(&mut self, lit: &Literal, node: &Location) {
        if let Some(idx) = self.constants.iter().position(|c| lit == c) {
            self.emit_op(OpCode::Push(idx), node);
        } else {
            self.constants.push(lit.clone().into());
            self.emit_op(OpCode::Push(self.constants.len() - 1), node);
        }
    }

    fn emit_const_and_push(&mut self, const_: Value, node: &Location) -> usize {
        let pos = self.emit_const(const_);
        self.emit_op(OpCode::Push(pos), node);
        pos
    }

    fn emit_const(&mut self, const_: Value) -> usize {
        if !matches!(const_, Value::Module(_))
            && let Some(idx) = self.constants.iter().position(|c| c == &const_)
        {
            return idx;
        }

        let pos = self.constants.len();
        self.constants.push(const_);
        pos
    }

    fn emit_save(&mut self, bind: VarDecl, node: &Location) {
        let len = self.scope().locals.len();

        let index = *self.scope_mut().locals.entry(bind).or_insert(len);
        self.emit_op(OpCode::Save(index), node);
    }

    fn emit_unique(&mut self, loc: &Location) -> Symbol {
        self.unique_counter += 1;

        let unique = format!("#{}", self.unique_counter).into();
        self.emit_save(unique, loc);

        unique
    }

    fn emit_load(&mut self, bind: &VarDecl, loc: &Location) {
        if let Some(offset) = self.scope().locals.get(bind) {
            self.emit_op(OpCode::Load(*offset), loc);
        } else {
            self.emit_op(OpCode::Loag(*bind), loc);
        }
    }

    fn if_expr(&mut self, cond: &Expr, then: &Expr, else_: &Expr, loc: &Location) {
        // compiles the codition
        self.expr(cond);

        // keeps track of the jump offset
        let then_label = self.scope().opcodes.len();
        self.emit_op(OpCode::Jmf(0), loc);

        // compiles the then branch
        self.expr(then);

        // keeps track of the else jump offset
        let else_label = self.scope().opcodes.len();
        self.emit_op(OpCode::Jmp(0), loc);

        // fix the then jump offset
        self.scope_mut().opcodes[then_label].opcode = OpCode::Jmf(self.scope().opcodes.len());

        self.expr(else_);

        // fix the else jump offset
        self.scope_mut().opcodes[else_label].opcode = OpCode::Jmp(self.scope().opcodes.len());
    }

    fn match_arm(&mut self, arm: &MatchArm, loc: &Location) -> usize {
        // creates a stack of jmp indexes to be fixed later
        let (declarations, fix_stack) = self.match_pattern(&arm.cond, false, loc);

        // emits the guard check if it exists
        let guard_label = if let Some(guard) = &arm.guard {
            self.expr(guard);
            let label = self.scope().opcodes.len();
            self.emit_op(OpCode::Jmf(0), loc);
            Some(label)
        } else {
            None
        };

        self.expr(&arm.body);

        // remove all the declarations from the local scope
        for decl in declarations {
            self.scope_mut().locals.remove(&decl);
        }

        // emit a new jump, since we need to jump to the end of the when if the condition was
        // met
        let jmp_label = self.scope().opcodes.len();
        self.emit_op(OpCode::Jmp(0), loc);

        // fix the jump offset
        for label in fix_stack {
            self.scope_mut().opcodes[label].opcode = OpCode::Jmf(self.scope().opcodes.len());
        }

        guard_label.map(|label| {
            self.scope_mut().opcodes[label].opcode = OpCode::Jmf(self.scope().opcodes.len());
        });

        jmp_label
    }

    fn match_pattern(
        &mut self,
        pattern: &Pattern,
        global: bool,
        loc: &Location,
    ) -> (Vec<VarDecl>, Vec<usize>) {
        match pattern {
            Pattern::Lit(lt) => {
                // compares the value against the literal
                self.emit_lit(lt, loc);
                self.emit_op(OpCode::Eq, loc);

                // in case it returns false, emit the necessary jump instruction
                let label = self.scope().opcodes.len();
                self.emit_op(OpCode::Jmf(0), loc);

                (vec![], vec![label])
            }

            Pattern::Id(id) if id.as_str() != "_" => {
                if global {
                    self.emit_op(OpCode::Savg(*id), loc);
                } else {
                    self.emit_save(*id, loc);
                }
                (vec![*id], vec![])
            }
            Pattern::Id(_) => {
                self.emit_op(OpCode::Pop, loc);
                <_>::default()
            }

            Pattern::Variant(path, args) => {
                // gets the tag of the value
                let name = path
                    .iter()
                    .map(Symbol::as_str)
                    .map(str::to_string)
                    .collect::<Vec<String>>()
                    .join(".");

                self.emit_op(OpCode::Dup, loc);

                let local = self.emit_unique(loc);

                // compares it with the tag of the value on the top of the stack
                self.emit_op(OpCode::TagOf, loc);
                self.emit_const_and_push(Symbol::from(name).into(), loc);
                self.emit_op(OpCode::Eq, loc);

                let mut declarations = vec![];

                // emits the jump instruction that will jump to the next clause if it doesn't match
                let mut labels = vec![self.scope().opcodes.len()];
                self.emit_op(OpCode::Jmf(0), loc);

                // gets the inner tuple from the tagged value
                self.emit_load(&local, loc);
                self.emit_op(OpCode::TagTup, loc);

                // checks if the two "tuples" have the same length
                self.emit_op(OpCode::Len, loc);
                self.emit_lit(&Literal::Num(args.len() as f64), loc);
                self.emit_op(OpCode::Eq, loc);

                // emit the jump place-holder
                labels.push(self.scope().opcodes.len());
                self.emit_op(OpCode::Jmf(0), loc);

                for (idx, arg) in args.iter().enumerate() {
                    self.emit_load(&local, loc);
                    self.emit_op(OpCode::TagTup, loc);
                    self.emit_op(OpCode::TupGet(idx), loc);

                    let (decls, offsets) = self.match_pattern(arg, global, loc);
                    labels.extend(offsets);
                    declarations.extend(decls);
                }

                (declarations, labels)
            }

            Pattern::Tuple(args) => {
                let local = self.emit_unique(loc);
                let mut labels = vec![];
                let mut declarations = vec![];

                self.emit_load(&local, loc);
                self.emit_op(OpCode::Len, loc);
                self.emit_const_and_push((args.len() as f64).into(), loc);
                self.emit_op(OpCode::Eq, loc);

                // emit the jump place-holder
                labels.push(self.scope().opcodes.len());
                self.emit_op(OpCode::Jmf(0), loc);

                for (index, arg) in args.iter().enumerate() {
                    self.emit_load(&local, loc);
                    self.emit_op(OpCode::TupGet(index), loc);

                    let (decls, offsets) = self.match_pattern(arg, global, loc);
                    labels.extend(offsets);
                    declarations.extend(decls);
                }

                (declarations, labels)
            }

            Pattern::List(head, tail) => {
                let local = self.emit_unique(loc);
                let mut labels = vec![];
                let mut declarations = vec![];

                self.emit_load(&local, loc);
                self.emit_const_and_push(List::new().into(), loc);
                self.emit_op(OpCode::Eq, loc);
                self.emit_op(OpCode::Not, loc);

                let offset = self.scope().opcodes.len();
                self.emit_op(OpCode::Jmf(0), loc);
                labels.push(offset);

                self.emit_load(&local, loc);
                self.emit_op(OpCode::Loag("List".into()), loc);
                self.emit_op(OpCode::Ref("head".into()), loc);
                self.emit_op(OpCode::Call(1), loc);

                let (ids, offsets) = self.match_pattern(head, global, loc);

                labels.extend(offsets);
                declarations.extend(ids);

                self.emit_load(&local, loc);
                self.emit_op(OpCode::Loag("List".into()), loc);
                self.emit_op(OpCode::Ref("tail".into()), loc);
                self.emit_op(OpCode::Call(1), loc);

                let (ids, offsets) = self.match_pattern(tail, global, loc);

                labels.extend(offsets);
                declarations.extend(ids);

                (declarations, labels)
            }

            Pattern::EmptyList => {
                self.emit_const_and_push(List::new().into(), loc);
                self.emit_op(OpCode::Eq, loc);

                let offset = self.scope().opcodes.len();

                self.emit_op(OpCode::Jmf(0), loc);

                (vec![], vec![offset])
            }
        }
    }

    fn match_expr(&mut self, cond: &Expr, arms: &[MatchArm], loc: &Location) {
        // compiles the condition
        self.expr(cond);

        let local = self.emit_unique(loc);

        // keep track of all the jump offsets
        let mut jmps = vec![];

        self.emit_const_and_push("Starting match".to_string().into(), loc);
        self.emit_op(OpCode::Pop, loc);

        for arm in arms {
            self.emit_load(&local, loc);
            let jmp = self.match_arm(arm, &arm.location);
            jmps.push(jmp);
        }

        // this section is ignored by any arm, since they jump to the next section in the end,
        // thus, if anything here is executed, it's a sign that the match couldn't match anything,
        // which is probably a bug, so it will just raise a new exception
        self.emit_const_and_push("Couldn't match any clause".to_string().into(), loc);
        self.emit_const_and_push(Symbol::from("MatchError").into(), loc);
        self.emit_op(OpCode::Loag("raise".into()), loc);
        self.emit_op(OpCode::Call(2), loc);

        // fix all the jump offsets
        let ip = self.scope().opcodes.len();
        for jmp in jmps {
            self.scope_mut().opcodes[jmp].opcode = OpCode::Jmp(ip);
        }
    }

    fn lambda_expr(&mut self, name: Option<Symbol>, lambda: &Lambda, loc: &Location) -> Fn {
        // creates the lambda scope
        self.scope_stack.push(Scope::new());

        let self_ref_patch = self.scope().opcodes.len();
        self.emit_op(OpCode::Nop, loc);

        if let Some(n) = name {
            self.emit_save(n, loc);
        }

        let mut fix_stack = vec![];

        // emit all the patterns, most of them are probably just variable assignments, but some of
        // them may be complex patterns, so we still need to check for the should_pop value
        for arg in &lambda.args {
            let (_, fixes) = self.match_pattern(arg, false, loc);

            fix_stack.extend(fixes);
        }

        for bind in &lambda.where_ {
            match bind {
                Bind::Def(def) => {
                    let lambda = self.lambda_expr(Some(def.bind), &def.value, loc);
                    self.emit_const_and_push(Value::Fn(lambda), loc);
                    self.emit_save(def.bind, loc);
                }
                Bind::Let(let_) => {
                    let mut declarations = Vec::new();
                    let mut fix_stack = Vec::new();
                    // compiles the value and pushes it on the stack
                    self.expr(&let_.value);

                    // try to match against the value
                    let (symbols, fixes) = self.match_pattern(&let_.bind, false, loc);
                    declarations.extend_from_slice(&symbols);
                    fix_stack.extend_from_slice(&fixes);

                    // emit a jump to ignore the
                    let jmp_label = self.scope().opcodes.len();
                    self.emit_op(OpCode::Jmp(0), loc);

                    for offset in fix_stack {
                        self.scope_mut().opcodes[offset].opcode =
                            OpCode::Jmf(self.scope().opcodes.len());
                    }

                    // emit the call to raise
                    self.emit_const_and_push("No match of rhs value".to_string().into(), loc);
                    self.emit_const_and_push(Symbol::from("MatchError").into(), loc);
                    self.emit_op(OpCode::Loag("raise".into()), loc);
                    self.emit_op(OpCode::Call(2), loc);

                    // patch the jump to the end
                    self.scope_mut().opcodes[jmp_label].opcode =
                        OpCode::Jmp(self.scope().opcodes.len());
                }
            }
        }

        // compiles the body
        self.expr(&lambda.body);

        // emit a jump to ignore the
        let jmp_label = self.scope().opcodes.len();
        self.emit_op(OpCode::Jmp(0), loc);

        for offset in fix_stack {
            self.scope_mut().opcodes[offset].opcode = OpCode::Jmf(self.scope().opcodes.len());
        }

        // emit the call to raise
        self.emit_const_and_push("No match of rhs value".to_string().into(), loc);
        self.emit_const_and_push(Symbol::from("MatchError").into(), loc);
        self.emit_op(OpCode::Loag("raise".into()), loc);
        self.emit_op(OpCode::Call(2), loc);

        // patch the jump to the end
        self.scope_mut().opcodes[jmp_label].opcode = OpCode::Jmp(self.scope().opcodes.len());

        // pops the lambda scope
        let Scope { mut opcodes, .. } = self.scope_stack.pop().unwrap();

        if name.is_some() {
            opcodes[self_ref_patch].opcode = OpCode::Push(self.constants.len());
        }

        // convert it to a `Fn` struct
        let func = Fn {
            body: FnKind::Bytecode(GcRef::from_vec(opcodes)),
            arity: lambda.args.len(),
            args: GcRef::from_vec(Vec::new()),
        };

        self.emit_const(Value::Fn(func));

        // push the function onto the stack
        func
    }

    fn let_expr<T>(&mut self, binds: &[T], body: &Expr, loc: &Location)
    where
        T: Borrow<LetBind>,
    {
        let mut declarations = Vec::new();
        let mut fix_stack = Vec::new();
        for LetBind { bind, value } in binds.iter().map(Borrow::borrow) {
            // compiles the value and pushes it on the stack
            self.expr(value);

            // try to match against the value
            let (symbols, fixes) = self.match_pattern(bind, false, loc);
            declarations.extend_from_slice(&symbols);
            fix_stack.extend_from_slice(&fixes);
        }

        self.expr(body);

        // remove all the declarations from the local scope
        for decl in declarations {
            self.scope_mut().locals.remove(&decl);
        }

        // emit a jump to ignore the
        let jmp_label = self.scope().opcodes.len();
        self.emit_op(OpCode::Jmp(0), loc);

        for offset in fix_stack {
            self.scope_mut().opcodes[offset].opcode = OpCode::Jmf(self.scope().opcodes.len());
        }

        // emit the call to raise
        self.emit_const_and_push("No match of rhs value".to_string().into(), loc);
        self.emit_const_and_push(Symbol::from("MatchError").into(), loc);
        self.emit_op(OpCode::Loag("raise".into()), loc);
        self.emit_op(OpCode::Call(2), loc);

        // patch the jump to the end
        self.scope_mut().opcodes[jmp_label].opcode = OpCode::Jmp(self.scope().opcodes.len());
    }

    fn expr(&mut self, node: &Expr) {
        let loc = &node.location;

        match &node.kind {
            // pushes a literal value onto the stack
            ExprKind::Lit(lit) => self.emit_lit(lit, loc),

            // compiles a lambda expression
            ExprKind::Lambda(lambda) => {
                let func = self.lambda_expr(None, lambda, loc);
                self.emit_const_and_push(Value::Fn(func), loc);
            }

            ExprKind::Do { body, next } => {
                self.expr(body);
                self.emit_op(OpCode::Pop, loc);
                self.expr(next);
            }

            ExprKind::App { callee, args, tail } => {
                // iterate over the arguments
                // pushing them onto the stack
                for arg in args {
                    self.expr(arg);
                }

                if args.len() > 1 {
                    self.emit_op(OpCode::RevN(args.len()), loc);
                }

                // compiles the caller
                self.expr(callee);

                // emits the `Call` opcode
                if *tail {
                    self.emit_op(OpCode::TCall(args.len()), loc);
                } else {
                    self.emit_op(OpCode::Call(args.len()), loc);
                }
            }

            ExprKind::Var(name) => {
                // get the local index
                let pred = self.scope().locals.get(name).copied();

                if let Some(idx) = pred {
                    // if the variable is in the current scope
                    // emit the `Load` opcode, which loads a local
                    self.emit_op(OpCode::Load(idx), loc);
                } else {
                    // otherwise emit the `Loag` opcode, which loads a global
                    self.emit_op(OpCode::Loag(*name), loc);
                }
            }

            ExprKind::If { cond, then, else_ } => self.if_expr(cond, then, else_, loc),
            ExprKind::Match { expr, arms } => self.match_expr(expr, arms, loc),
            ExprKind::Let { binds, body } => self.let_expr(binds, body, loc),
            ExprKind::Def {
                bind:
                    DefBind {
                        bind,
                        value: lambda,
                    },
                body,
            } => {
                // compiles the value
                let f = self.lambda_expr(Some(*bind), lambda, loc);
                self.emit_const_and_push(Value::Fn(f), loc);
                // emits the `Save` instruction
                self.emit_save(*bind, loc);
                self.expr(body);
            }

            ExprKind::Binary { left, op, right } if op == &BinOp::And => {
                // compiles the left side of the and expression
                self.expr(left);

                // duplicate the value on the stack
                self.emit_op(OpCode::Dup, loc);

                // keeps track of the jump location
                let then_label = self.scope().opcodes.len();
                self.emit_op(OpCode::Jmf(0), loc);

                // pop's the duplicated left value
                self.emit_op(OpCode::Pop, loc);
                self.expr(right);

                // fix the jump offset
                self.scope_mut().opcodes[then_label].opcode =
                    OpCode::Jmf(self.scope().opcodes.len());
            }

            ExprKind::Binary { left, op, right } if op == &BinOp::Or => {
                // compiles the left side of the and expression
                self.expr(left);

                // duplicate the value on the stack
                self.emit_op(OpCode::Dup, loc);

                // negates the value on the stack, since this is an or
                self.emit_op(OpCode::Not, loc);

                // keeps track of the jump location
                let then_label = self.scope().opcodes.len();
                self.emit_op(OpCode::Jmf(0), loc);

                // pop's the duplicated left value
                self.emit_op(OpCode::Pop, loc);
                self.expr(right);

                // fix the jump offset
                self.scope_mut().opcodes[then_label].opcode =
                    OpCode::Jmf(self.scope().opcodes.len());
            }

            ExprKind::Binary { left, op, right } => {
                self.expr(left);
                self.expr(right);
                self.emit_ops((*op).into(), loc);
            }

            ExprKind::List(xs) => {
                // prepend each element to the list, in the reverse order
                // since it's a linked list
                for x in xs {
                    self.expr(x);
                }

                // emits the empty list
                self.emit_const_and_push(Value::List(List::new()), loc);

                for _ in 0..xs.len() {
                    self.emit_op(OpCode::Prep, loc);
                }
            }

            ExprKind::Cons { head, tail } => {
                self.expr(head);
                self.expr(tail);

                // prepend the head to the tail
                self.emit_op(OpCode::Prep, loc);
            }

            ExprKind::UnOp(op, right) => {
                self.expr(right);
                self.emit_ops((*op).into(), loc);
            }

            // compiles a method reference access
            ExprKind::MethodRef { ty, method } => {
                self.expr(ty);
                self.emit_op(OpCode::Ref(*method), loc);
            }

            ExprKind::Try { body, bind, rescue } => {
                // keeps track of the try location
                let try_label = self.scope().opcodes.len();
                self.emit_op(OpCode::Try(0), loc);

                // compiles the body
                self.expr(body);

                // ends the try block
                self.emit_op(OpCode::EndTry, loc);

                // keep track of the new jump location
                let end_label = self.scope().opcodes.len();
                self.emit_op(OpCode::Jmp(0), loc);

                // fix the try jump offset
                self.scope_mut().opcodes[try_label].opcode =
                    OpCode::Try(self.scope().opcodes.len());

                // pop the return from the try block
                self.emit_op(OpCode::Pop, loc);

                // saves the exception to the bind
                self.emit_save(*bind, loc);

                // compiles the rescue block
                self.expr(rescue);

                // fix the end of the rescue block
                self.scope_mut().opcodes[end_label].opcode =
                    OpCode::Jmp(self.scope().opcodes.len());
            }

            ExprKind::Tuple(xs) => {
                for x in xs.iter().rev() {
                    self.expr(x);
                }

                self.emit_op(OpCode::Tup(xs.len()), loc);
            }
        }
    }

    fn stmt(&mut self, node: &Stmt) {
        let loc = &node.location;

        match &node.kind {
            // compiles a `def` statement into a `Savg` instruction
            StmtKind::Def(DefBind { bind, value, .. }) => {
                let lambda = self.lambda_expr(Some(*bind), value, loc);
                self.emit_const_and_push(Value::Fn(lambda), loc);
                self.emit_op(OpCode::Savg(*bind), &node.location);
            }

            // compiles a `let` statement into a `Savg` instruction
            StmtKind::Let { bind, value } => {
                // compiles the value and pushes it on the stack
                self.expr(value);

                // try to match against the value
                let (_, fix_stack) = self.match_pattern(bind, true, loc);

                // emit a jump to ignore the
                let jmp_label = self.scope().opcodes.len();
                self.emit_op(OpCode::Jmp(0), loc);

                for offset in fix_stack {
                    self.scope_mut().opcodes[offset].opcode =
                        OpCode::Jmf(self.scope().opcodes.len());
                }

                // emit the call to raise
                self.emit_const_and_push("No match of rhs value".to_string().into(), loc);
                self.emit_const_and_push(Symbol::from("MatchError").into(), loc);
                self.emit_op(OpCode::Loag("raise".into()), loc);
                self.emit_op(OpCode::Call(2), loc);

                // patch the jump to the end
                self.scope_mut().opcodes[jmp_label].opcode =
                    OpCode::Jmp(self.scope().opcodes.len());
            }

            // compiles a `module` declaration into an YexModule and save the module to a global name
            StmtKind::Type {
                name,
                variants,
                members,
            } => {
                self.type_(name, variants, members, &node.location);
            }
        }

        self.unique_counter = 0;
    }

    fn type_(
        &mut self,
        decl: &VarDecl,
        variants: &[(VarDecl, Vec<VarDecl>)],
        members: &[DefBind],
        loc: &Location,
    ) {
        let mut table = EnvTable::new();
        for m in members {
            let func = Value::Fn(self.lambda_expr(Some(m.bind), &m.value, loc));
            table.insert(m.bind, func);
        }

        let index = self.constants.len();
        self.constants.push(YexModule::default().into()); // place-holder, since I'm still building the type I can't emit it yet.

        let mut patch_list = vec![];

        for (name, args) in variants {
            if args.is_empty() {
                patch_list.push((name, name.as_str().split('.').next_back().unwrap().into()));
                continue;
            }

            let scope = Scope::new();
            self.scope_stack.push(scope);

            self.emit_op(OpCode::Tup(args.len()), loc);
            self.emit_op(OpCode::Push(index), loc);
            self.emit_op(OpCode::Tag(*name), loc);

            let Scope { opcodes, .. } = self.scope_stack.pop().unwrap();

            let constructor = Fn {
                body: FnKind::Bytecode(GcRef::from_vec(opcodes)),
                arity: args.len(),
                args: GcRef::from_vec(vec![]),
            };

            table.insert(
                name.as_str().split('.').next_back().unwrap().into(),
                constructor.into(),
            );
        }

        let mut type_ = GcRef::new(YexModule::new(*decl, table));
        for (path, entry) in patch_list {
            let clone = type_;
            type_.as_mut().fields.insert(
                entry,
                Value::Tagged(GcRef::new(vm::literal::tagged::Tagged {
                    module: clone,
                    name: *path,
                    tuple: vec![].into(),
                })),
            );
        }

        self.constants[index] = Value::Module(type_);
        self.emit_op(OpCode::Push(index), loc);
        self.emit_op(OpCode::Savg(*decl), loc);
    }

    #[must_use]
    /// # Panics
    /// Only panics on compiler failure
    pub fn compile_stmts(mut self, stmts: &[Stmt]) -> (Bytecode, Vec<Value>) {
        self.scope_stack.push(Scope::new());
        for stmt in stmts {
            self.stmt(stmt);
        }
        (
            GcRef::from_vec(self.scope_stack.pop().unwrap().opcodes),
            self.constants,
        )
    }
}
