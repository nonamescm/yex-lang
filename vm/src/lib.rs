#![deny(missing_docs, clippy::all)]
#![warn(clippy::pedantic)]
#![allow(
    unused_unsafe,
    static_mut_refs,
    clippy::unit_arg,
    clippy::option_map_unit_fn,
    clippy::module_name_repetitions,
    clippy::needless_pass_by_value,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::unnecessary_wraps,
    clippy::too_many_lines,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::inline_always,
    clippy::needless_continue,
    clippy::clone_on_copy,
    clippy::cast_ptr_alignment,
    rust_analyzer::inactive_code
)]
//! Virtual Machine implementation for the yex programming language
#[allow(missing_docs)]
pub mod env;
#[allow(missing_docs)]
pub mod error;
#[doc(hidden)]
pub mod gc;
#[allow(missing_docs)]
pub mod literal;
mod opcode;
mod prelude;
mod stack;

use gc::GcRef;
use literal::TryGet;

use crate::{
    error::{InterpretError, InterpretResult},
    gc::GC,
    literal::tagged::Tagged,
};

pub use crate::{
    env::EnvTable,
    literal::{
        Value,
        fun::{Fn, FnKind},
        list::List,
        symbol::Symbol,
        tuple::Tuple,
        yexmodule::YexModule,
    },
    opcode::{OpCode, OpCodeMetadata},
    stack::StackVec,
};

const NIL: Value = Value::Nil;

static mut LINE: u16 = 1;
static mut COLUMN: u16 = 1;

#[macro_export]
#[doc(hidden)]
macro_rules! raise {
    ($err: ident, $($fmtargs:expr),*) => {{
        Err($crate::raise_err!($err, $($fmtargs),*))
    }};
}

#[macro_export]
#[doc(hidden)]
macro_rules! raise_err {
    ($error: ident, $($fmtargs:expr),*) => {
        unsafe {
            let msg = $crate::Symbol::new(stringify!($error));
            $crate::error::InterpretError {
                line: $crate::LINE,
                column: $crate::COLUMN,
                err: msg,
                msg: format!($($fmtargs),*),
            }
        }
    };
}

#[cfg(debug_assertions)]
#[macro_export]
#[doc(hidden)]
macro_rules! debug {
    () => {
        std::eprintln!(
            "[{}:{}:{}]",
            std::file!(),
            std::line!(),
            std::column!(),
        )
    };
    ($msg:literal) => {
        std::eprintln!(
            "[{}:{}:{}] {}",
            std::file!(),
            std::line!(),
            std::column!(),
            $msg,
        )
    };
    ($val:expr $(,)?) => {
        match $val {
            tmp => {
                std::eprintln!(
                    "[{}:{}:{}] {} = {:#?}",
                    std::file!(),
                    std::line!(),
                    std::column!(),
                    std::stringify!($val),
                    &tmp,
                );
                tmp
            }
        }
    };
    ($fmt:literal, $($val:expr),+ $(,)?) => {
        std::eprint!(
            "[{}:{}:{}] ",
            std::file!(),
            std::line!(),
            std::column!(),
        );
        std::eprintln!($fmt, $($val),+);
    };
    ($val:expr, $($rest:expr),+ $(,)?) => {
        (
            $crate::debug!($val),
            $crate::debug!($($rest),+),
        )
    };
}

#[cfg(not(debug_assertions))]
#[macro_export]
#[doc(hidden)]
macro_rules! debug {
    ($($_:tt)+) => {
        ()
    };
}

type Stack = Box<[Value]>;
const STACK_CAP: usize = 1 << 20;

fn stack() -> Stack {
    vec![Value::Nil; STACK_CAP].into_boxed_slice()
}

/// Bytecode for the virtual machine, contains the instructions to be executed and the constants to
/// be loaded
pub type Bytecode = GcRef<[OpCodeMetadata]>;

use std::{ops, ptr};

struct Frame {
    bytecode: Bytecode,
    locals: usize,
    ip: usize,
}

struct Cursor {
    code: *const [OpCodeMetadata],
    ip: usize,
    locals_base: usize,
}

impl Cursor {
    fn new(frame: &Frame, used_locals: usize) -> Self {
        Self {
            code: frame.bytecode.as_ref(),
            ip: frame.ip,
            locals_base: used_locals - frame.locals,
        }
    }
    fn at_end(&self) -> bool {
        self.ip >= self.code.len()
    }
    unsafe fn fetch(&self) -> OpCode {
        debug_assert!(self.ip < self.code.len());
        unsafe { (*self.code.cast::<OpCodeMetadata>().add(self.ip)).opcode }
    }
}

#[derive(Copy, Clone)]
struct Handler {
    offset: usize,
    frames: usize,
    stack: usize,
    used_locals: usize,
    frame_locals: usize,
}

/// Implements the Yex virtual machine, which runs the [`crate::OpCode`] instructions in a stack
/// model
pub struct VirtualMachine {
    stack: Stack,
    stack_top: *mut Value,
    locals: Vec<Value>,
    used_locals: usize,
    /// the constants of the bytecode
    pub constants: Vec<Value>,
    shared_roots: Vec<Value>,
    globals: EnvTable,
    frames: Vec<Frame>,
    handlers: Vec<Handler>,
}

impl VirtualMachine {
    /// Reset the instruction pointer and the stack
    pub fn reset(&mut self) {
        self.stack = stack();
        self.stack_top = self.stack.as_mut_ptr();
    }

    /// sets the constants for execution
    pub fn set_consts(&mut self, constants: Vec<Value>) {
        self.constants = constants;
    }

    /// Get the value of a global variable
    pub fn get_global<T: Into<Symbol>>(&self, name: T) -> Option<Value> {
        self.globals.get(&name.into())
    }

    /// Set the value of a global variable
    pub fn set_global<T: Into<Symbol>>(&mut self, name: T, value: Value) {
        self.globals.insert(name.into(), value);
    }

    /// Executes a given set of bytecode instructions
    pub fn run(&mut self, start: Bytecode) -> InterpretResult<()> {
        let ret = self.run_until(start, 0);
        self.frames.clear();
        ret
    }

    /// Runs the current program until it hits the specified stack
    /// frame depth.
    pub fn run_until(&mut self, start: Bytecode, until: usize) -> InterpretResult<()> {
        debug!(start, &self.constants);

        self.frames.push(Frame {
            bytecode: start,
            ip: 0,
            locals: 0,
        });

        loop {
            match self.exec(until) {
                Ok(()) => return Ok(()),
                Err(e) if self.handle_exception(&e) => continue,
                Err(mut e) => unsafe {
                    let frame = &self.frames[self.frames.len() - 1];
                    LINE = frame.bytecode[frame.ip].line;
                    COLUMN = frame.bytecode[frame.ip].column;
                    e.line = LINE;
                    e.column = COLUMN;
                    return Err(e);
                },
            };
        }
    }

    fn handle_exception(&mut self, err: &InterpretError) -> bool {
        let Some(h) = self.handlers.pop() else {
            return false;
        };

        self.frames.truncate(h.frames);
        self.set_stack_len(h.stack);
        self.used_locals = h.used_locals;

        let last = self.frames.last_mut().unwrap();
        last.locals = h.frame_locals;
        last.ip = h.offset + 1;
        self.push(err.err.into());

        true
    }

    fn exec(&mut self, until: usize) -> InterpretResult<()> {
        while self.frames.len() > until
            && let Some(fi) = self.frames.len().checked_sub(1)
        {
            let mut cursor = unsafe { Cursor::new(&self.frames[fi], self.used_locals) };
            let result = self.run_frame(fi, &mut cursor);
            if let Some(f) = self.frames.get_mut(fi) {
                f.ip = cursor.ip;
            }
            result?;
        }
        Ok(())
    }

    #[inline]
    fn run_frame(&mut self, fi: usize, cur: &mut Cursor) -> InterpretResult<()> {
        loop {
            if cur.at_end() {
                let f = self.frames.pop().unwrap();
                self.used_locals -= f.locals;
                if !self.handlers.is_empty() {
                    self.handlers.retain(|h| h.frames <= self.frames.len());
                }
                debug!("FINISHED STACK FRAME");
                return Ok(());
            }

            let op = unsafe { cur.fetch() };

            match op {
                OpCode::Try(offset) => self.handlers.push(Handler {
                    offset,
                    frames: self.frames.len(),
                    stack: self.stack_len(),
                    used_locals: self.used_locals,
                    frame_locals: self.frames[fi].locals,
                }),
                OpCode::EndTry => {
                    self.handlers.pop();
                }

                OpCode::Jmp(o) => {
                    cur.ip = o;
                    continue;
                }
                OpCode::Jmf(o) => {
                    if !self.pop().to_bool() {
                        cur.ip = o;
                        continue;
                    }
                }

                OpCode::Call(arity) => {
                    if unsafe { GC.should_collect() } {
                        self.mark_all_roots();
                        unsafe { GC.sweep() };
                    }

                    let fun: Fn = self.pop().get()?;
                    if arity < fun.arity {
                        let len = self.stack_len();
                        let at = len - arity;
                        let args: Vec<Value> = self.stack[at..len].iter().rev().copied().collect();
                        self.set_stack_len(at);
                        self.push(Value::Fn(fun.apply(&args)));
                    } else {
                        if arity > fun.arity {
                            raise!(CallError, "Too many arguments passed to function {:?}", fun)?;
                        }
                        debug!("decode_instruction: arity = {}", arity);
                        match fun.body {
                            FnKind::Bytecode(bc) => {
                                if self.stack_len() + fun.args.len() + 256 >= STACK_CAP {
                                    raise!(StackOverflow, "Operand stack exhausted")?;
                                }
                                cur.ip += 1;
                                self.push_all(&fun.args);
                                self.frames.push(Frame {
                                    bytecode: bc,
                                    ip: 0,
                                    locals: 0,
                                });
                                return Ok(());
                            }
                            FnKind::Native(fp) => {
                                self.frames[fi].ip = cur.ip;

                                let len = self.stack_len();
                                let at = len - arity;
                                let current_shared_roots = self.shared_roots.len();
                                let mut args: Vec<Value> =
                                    Vec::with_capacity(arity + fun.args.len());
                                args.extend(fun.args.iter().rev().copied());
                                args.extend(self.stack[at..len].iter().rev().copied());
                                self.set_stack_len(at);
                                self.shared_roots.extend_from_slice(&args);
                                debug!("call_native: args.len() = {}", args.len());
                                let result = fp(self, args)?;
                                self.shared_roots.truncate(current_shared_roots);
                                self.push(result);
                                *cur = Cursor::new(&self.frames[fi], self.used_locals);
                            }
                        }
                    }
                }

                OpCode::TCall(arity) => {
                    self.valid_tail_call(arity, self.frames[fi].bytecode)?;
                    self.used_locals -= self.frames[fi].locals;
                    self.frames[fi].locals = 0;
                    self.handlers.retain(|h| h.frames < self.frames.len());
                    cur.ip = 0;
                    cur.locals_base = self.used_locals;
                    continue;
                }
                OpCode::Nop => (),

                // Stack manipulation
                OpCode::Push(value) => {
                    let value = self.constants[value];
                    self.push(value);
                }
                OpCode::Pop => {
                    self.pop();
                }

                OpCode::Dup => {
                    let value = self.pop();
                    self.push(value);
                    self.push(value);
                }

                OpCode::Swap(a, b) => unsafe {
                    let a = std::ptr::from_mut(self.stack.get_unchecked_mut(a));
                    let b = std::ptr::from_mut(self.stack.get_unchecked_mut(b));
                    ptr::swap(a, b);
                },

                OpCode::Rev => {
                    let (a, b) = self.pop_two();
                    self.push(b);
                    self.push(a);
                }

                OpCode::RevN(n) => {
                    let len = self.stack_len();
                    self.stack[len - n..len].reverse();
                }

                // mathematical operators
                OpCode::Add => self.binop(|a, b| a + b)?,
                OpCode::Sub => self.binop(|a, b| a - b)?,
                OpCode::Mul => self.binop(|a, b| a * b)?,
                OpCode::Div => self.binop(|a, b| a / b)?,
                OpCode::Rem => self.binop(|a, b| a % b)?,

                // bitwise operators
                OpCode::BitAnd => self.binop(|a, b| a & b)?,
                OpCode::BitOr => self.binop(|a, b| a | b)?,
                OpCode::Xor => self.binop(|a, b| a ^ b)?,
                OpCode::Shl => self.binop(|a, b| a << b)?,
                OpCode::Shr => self.binop(|a, b| a >> b)?,

                // comparison operators
                OpCode::Eq => self.binop(|a, b| Ok(a == b))?,
                OpCode::Less => {
                    let (a, b) = self.pop_two();
                    self.push(a.ord_cmp(&b)?.is_lt().into());
                }
                OpCode::LessEq => {
                    let (a, b) = self.pop_two();
                    self.push(a.ord_cmp(&b)?.is_le().into());
                }

                // unary operators
                OpCode::Not => {
                    let value = self.pop();
                    self.push(!value);
                }
                OpCode::Len => {
                    let value = self.pop();
                    self.push(Value::Num(value.len() as f64));
                }
                OpCode::Neg => {
                    let value = self.pop();
                    self.try_push(-value)?;
                }

                // locals manipulation
                OpCode::Load(offset) => {
                    let value = self.locals[offset + cur.locals_base];
                    self.push(value);
                }
                OpCode::Save(offset) => {
                    let value = self.pop();

                    if self.used_locals + 1 >= self.locals.capacity() {
                        let cap = self.locals.capacity();
                        self.locals.resize(cap * 2, NIL);
                    }

                    self.locals[offset + cur.locals_base] = value;
                    self.used_locals += 1;
                    self.frames[fi].locals += 1;
                }

                // globals manipulation
                OpCode::Loag(name) => {
                    let value = match self.get_global(name) {
                        Some(value) => value,
                        None => raise!(NameError, "Undefined variable '{}'", name)?,
                    };
                    self.push(value);
                }
                OpCode::Savg(name) => {
                    let value = self.pop();
                    if self.globals.get(&name).is_some() {
                        raise!(NameError, "Tried to reassign global variable '{}'", name)?;
                    }
                    self.set_global(name, value);
                }

                // list manipulation
                OpCode::Prep => {
                    let list: List = self.pop().get()?;
                    let value = self.pop();

                    self.push(list.prepend(value).into());
                }

                OpCode::New => {
                    todo!()
                }

                OpCode::Type => {
                    let value = self.pop();
                    self.push(Value::Module(value.type_of()));
                }

                OpCode::Ref(method) => {
                    let ty: GcRef<YexModule> = self.pop().get()?;

                    let method = ty.fields.get(&method).ok_or_else(|| {
                        raise_err!(
                            FieldError,
                            "Undefined method '{}' for type '{}'",
                            method,
                            ty.name
                        )
                    })?;

                    self.push(method);
                }

                OpCode::Tup(len) => {
                    let mut tup = vec![];
                    for _ in 0..len {
                        tup.push(self.pop());
                    }
                    self.push(tup.into());
                }

                OpCode::TupGet(index) => {
                    let tup: Tuple = self.pop().get()?;
                    let elem = tup.0.get(index).unwrap(); // this SHOULD be unreachable
                    self.push(*elem);
                }

                OpCode::Tag(tag) => {
                    let module: GcRef<YexModule> = self.pop().get()?;
                    let tup: Tuple = self.pop().get()?;

                    self.push(Value::Tagged(GcRef::new(Tagged {
                        module,
                        name: tag,
                        tuple: tup,
                    })));
                }

                OpCode::TagOf => match self.pop() {
                    Value::Tagged(tag) => self.push(tag.name.into()),
                    _ => self.push(NIL),
                },

                OpCode::TagTup => {
                    let tag: GcRef<Tagged> = self.pop().get()?;
                    self.push(tag.tuple.into());
                }
            }

            cur.ip += 1;
        }
    }

    #[cfg(debug_assertions)]
    /// Debug the values on the stack and in the bytecode
    pub fn debug_stack(&self, instruction: &OpCode) {
        debug!(&self.stack);
        debug!(instruction);
    }

    #[cfg(not(debug_assertions))]
    /// Debug the values on the stack and in the bytecode
    pub fn debug_stack(&self, _: &OpCode) {}

    #[inline]
    fn valid_tail_call(&mut self, arity: usize, frame: Bytecode) -> InterpretResult<()> {
        let fun: Fn = self.pop().get()?;

        match fun.body {
            FnKind::Bytecode(_) if fun.arity != arity => {
                raise!(TailCallError, "Wrong arity for tail call.")
            }
            FnKind::Bytecode(bytecode) if !ptr::addr_eq(bytecode.inner(), frame.inner()) => {
                raise!(TailCallError, "Attempted to tail into different function.")
            }
            FnKind::Native(_) => {
                raise!(TailCallError, "Attempted to tail into native function.")
            }
            FnKind::Bytecode(_) => Ok(()),
        }
    }

    #[track_caller]
    #[inline(always)]
    pub(crate) fn push(&mut self, constant: Value) {
        debug_assert!(self.stack_len() + 1 < STACK_CAP);
        unsafe {
            *self.stack_top = constant;
            self.stack_top = self.stack_top.add(1);
        }
    }

    pub(crate) fn push_all(&mut self, constants: &[Value]) {
        unsafe {
            debug_assert!(self.stack_len() + constants.len() < STACK_CAP);
        }

        for v in constants {
            unsafe {
                *self.stack_top = *v;
                self.stack_top = self.stack_top.add(1);
            }
        }
    }

    #[track_caller]
    #[inline(always)]
    /// Pops the top of the current stack
    pub fn pop(&mut self) -> Value {
        debug_assert!(self.stack_len() > 0);
        unsafe {
            self.stack_top = self.stack_top.sub(1);
            *self.stack_top
        }
    }

    fn binop<T, F>(&mut self, f: F) -> InterpretResult<()>
    where
        T: Into<Value>,
        F: ops::Fn(Value, Value) -> InterpretResult<T>,
    {
        let (a, b) = self.pop_two();
        Ok(self.push(f(b, a)?.into()))
    }

    #[inline(always)]
    fn pop_two(&mut self) -> (Value, Value) {
        debug_assert!(self.stack_len() >= 2);
        unsafe {
            self.stack_top = self.stack_top.sub(2);
            (*self.stack_top, *self.stack_top.add(1))
        }
    }

    fn stack_len(&self) -> usize {
        unsafe { self.stack_top.offset_from_unsigned(self.stack.as_ptr()) }
    }

    #[inline(always)]
    fn set_stack_len(&mut self, len: usize) {
        self.stack_top = unsafe { self.stack.as_mut_ptr().add(len) };
    }

    fn try_push(&mut self, constant: InterpretResult<Value>) -> InterpretResult<()> {
        Ok(self.push(constant?))
    }

    fn mark_all_roots(&mut self) {
        for mut root in self.globals.iter().map(|t| t.1) {
            root.mark_children();
        }
        for mut root in self.stack[..self.stack_len()].iter().copied() {
            root.mark_children();
        }
        for mut root in self.constants.iter().copied() {
            root.mark_children();
        }
        for root in &mut self.locals {
            root.mark_children();
        }
        for mut root in self.frames.iter().map(|f| f.bytecode) {
            root.mark();
        }
        for root in &mut self.shared_roots {
            root.mark_children();
        }
    }
}

impl Default for VirtualMachine {
    fn default() -> Self {
        let mut stack: Stack = stack();

        let prelude = prelude::prelude();
        Self {
            stack_top: stack.as_mut_ptr(),
            stack,
            locals: vec![NIL; u16::MAX.into()],
            used_locals: 0,
            constants: Vec::new(),
            globals: prelude,
            frames: vec![],
            handlers: vec![],
            shared_roots: vec![],
        }
    }
}
