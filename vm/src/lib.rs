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
use literal::{
    TryGet,
    fun::{FnArgs, NativeFn},
};

use crate::{
    error::{InterpretError, InterpretResult},
    gc::GC,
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

const STACK_SIZE: usize = 2usize.pow(10);
const NIL: Value = Value::Nil;

static mut LINE: usize = 1;
static mut COLUMN: usize = 1;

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

type Stack = Vec<Value>;

/// Bytecode for the virtual machine, contains the instructions to be executed and the constants to
/// be loaded
pub type Bytecode = GcRef<[OpCodeMetadata]>;

use std::{mem::swap, ops, ptr};

#[derive(Clone)]
struct Frame {
    bytecode: Bytecode,
    locals: usize,
    ip: usize,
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
        self.stack = vec![];
    }

    /// sets the constants for execution
    pub fn set_consts(&mut self, constants: Vec<Value>) {
        self.constants = constants;
    }

    /// Pop's the last value on the stack
    #[must_use]
    pub fn pop_last(&self) -> &Value {
        self.stack.last().unwrap_or(&Value::Nil)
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
                e => return e,
            };
        }
    }

    fn handle_exception(&mut self, err: &InterpretError) -> bool {
        let Some(h) = self.handlers.pop() else {
            return false;
        };

        self.frames.truncate(h.frames);
        self.stack.truncate(h.stack);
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
            self.decode_instruction(fi)?;
        }
        Ok(())
    }

    #[inline]
    fn decode_instruction(&mut self, fi: usize) -> InterpretResult<()> {
        if self.frames[fi].ip >= self.frames[fi].bytecode.as_ref().len() {
            let f = self.frames.pop().unwrap();
            self.used_locals -= f.locals;
            self.handlers.retain(|h| h.frames <= self.frames.len());
            debug!("FINISHED STACK FRAME");
            return Ok(());
        }

        let meta = self.frames[fi].bytecode[self.frames[fi].ip];
        unsafe {
            LINE = meta.line;
            COLUMN = meta.column;
        }
        let op = meta.opcode;
        //self.debug_stack(&op);

        match op {
            OpCode::Try(offset) => self.handlers.push(Handler {
                offset,
                frames: self.frames.len(),
                stack: self.stack.len(),
                used_locals: self.used_locals,
                frame_locals: self.frames[fi].locals,
            }),
            OpCode::EndTry => {
                self.handlers.pop();
            }

            OpCode::Jmp(o) => {
                self.frames[fi].ip = o;
                return Ok(());
            }
            OpCode::Jmf(o) => {
                if !self.pop().to_bool() {
                    self.frames[fi].ip = o;
                    return Ok(());
                }
            }

            OpCode::Call(arity) => {
                if unsafe { GC.should_collect() } {
                    self.mark_all_roots();
                    unsafe { GC.sweep() };
                }

                self.debug_stack(&op);
                let fun: Fn = self.pop().get()?;
                if arity < fun.arity {
                    let mut args = vec![];
                    for _ in 0..arity {
                        args.push(self.pop());
                    }
                    self.push(Value::Fn(fun.apply(&args)));
                } else {
                    if arity > fun.arity {
                        raise!(CallError, "Too many arguments passed to function {:?}", fun)?;
                    }
                    debug!("decode_instruction: arity = {}", arity);
                    let args = self.call_args(arity, &fun);
                    match fun.body {
                        FnKind::Bytecode(bc) => {
                            self.frames[fi].ip += 1;
                            for a in args.iter() {
                                self.push(*a);
                            }
                            self.frames.push(Frame {
                                bytecode: bc,
                                ip: 0,
                                locals: 0,
                            });
                            return Ok(());
                        }
                        FnKind::Native(p) => self.call_native(p, args)?,
                    }
                }
            }

            OpCode::TCall(arity) => {
                self.valid_tail_call(arity, self.frames[fi].bytecode)?;
                self.used_locals -= self.frames[fi].locals;
                self.frames[fi].locals = 0;
                self.frames[fi].ip = 0;
                self.handlers.retain(|h| h.frames < self.frames.len());
                return Ok(());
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
                let mut vec = vec![];
                for _ in 0..n {
                    vec.push(self.pop());
                }
                for elem in vec {
                    self.push(elem);
                }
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
                let value = self.locals[offset + self.used_locals - self.frames[fi].locals];
                self.push(value);
            }
            OpCode::Save(offset) => {
                let value = self.pop();

                if self.used_locals + 1 >= self.locals.capacity() {
                    let cap = self.locals.capacity();
                    self.locals.resize(cap * 2, NIL);
                }

                self.locals[offset + (self.used_locals - self.frames[fi].locals)] = value;
                self.used_locals += 1;
                self.frames[fi].locals += 1;
            }
            OpCode::Drop(_) => {
                self.frames[fi].locals -= 1;
                self.used_locals -= 1;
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

                let method = ty.fields.get(&method).ok_or(raise_err!(
                    FieldError,
                    "Undefined method '{}' for type '{}'",
                    method,
                    ty.name
                ))?;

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

                self.push(Value::Tagged(module, tag, tup));
            }

            OpCode::TagOf => match self.pop() {
                Value::Tagged(_, tag, _) => self.push(tag.into()),
                _ => self.push(NIL),
            },

            OpCode::TagTup => {
                let (_, _, tup) = self.pop().get()?;
                self.push(tup.into());
            }
        }

        //self.debug_stack(&op);

        self.frames[fi].ip += 1;
        Ok(())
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
    fn call_args(&mut self, arity: usize, fun: &Fn) -> GcRef<FnArgs> {
        let mut args = vec![Value::Nil; arity];

        for i in (1..).take(arity) {
            unsafe { args[arity - i] = self.pop() };
        }

        unsafe { args.set_len(arity) };

        for arg in fun.args.iter() {
            args.push(*arg);
        }

        GcRef::from_vec(args)
    }

    #[inline]
    fn call_native(&mut self, fp: NativeFn, args: GcRef<FnArgs>) -> InterpretResult<()> {
        let args = args.as_ref().iter().copied().rev().collect::<Vec<_>>();
        let current_shared_roots = self.shared_roots.len();
        self.shared_roots.extend_from_slice(&args);
        debug!("call_native: args.len() = {}", args.len());
        let result = fp(self, args);
        self.shared_roots.truncate(current_shared_roots);
        self.try_push(result)
    }

    #[inline]
    fn valid_tail_call(&mut self, arity: usize, frame: Bytecode) -> InterpretResult<()> {
        let fun: Fn = self.pop().get()?;

        match fun.body {
            FnKind::Bytecode(_) if fun.arity != arity => {
                raise!(TailCallError, "Wrong arity for tail call.")
            }
            FnKind::Bytecode(bytecode) if bytecode != frame => {
                raise!(TailCallError, "Attempted to tail into different function.")
            }
            FnKind::Native(_) => {
                raise!(TailCallError, "Attempted to tail into native function.")
            }
            FnKind::Bytecode(_) => Ok(()),
        }
    }

    #[track_caller]
    pub(crate) fn push(&mut self, constant: Value) {
        self.stack.push(constant);
    }

    #[track_caller]
    pub(crate) fn pop(&mut self) -> Value {
        self.stack.pop().unwrap()
    }

    fn binop<T, F>(&mut self, f: F) -> InterpretResult<()>
    where
        T: Into<Value>,
        F: ops::Fn(Value, Value) -> InterpretResult<T>,
    {
        let a = self.pop();
        let b = self.pop();
        Ok(self.push(f(b, a)?.into()))
    }

    fn pop_two(&mut self) -> (Value, Value) {
        let mut ret = (self.pop(), self.pop());
        swap(&mut ret.0, &mut ret.1);
        ret
    }

    fn try_push(&mut self, constant: InterpretResult<Value>) -> InterpretResult<()> {
        Ok(self.push(constant?))
    }

    fn mark_all_roots(&mut self) {
        for mut root in self.globals.iter().map(|t| t.1) {
            root.mark_children();
        }
        for mut root in self.stack.iter().copied() {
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
        let stack: Stack = Vec::with_capacity(STACK_SIZE);

        let prelude = prelude::prelude();
        Self {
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
