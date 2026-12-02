#![deny(missing_docs, clippy::all)]
#![warn(clippy::pedantic)]
#![allow(
    unused_unsafe,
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
    clippy::missing_panics_doc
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

use crate::error::InterpretResult;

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

type Stack = Vec<Value>;

/// Bytecode for the virtual machine, contains the instructions to be executed and the constants to
/// be loaded
pub type Bytecode = Vec<OpCodeMetadata>;

use std::{mem::swap, ops, ptr};
/// Implements the Yex virtual machine, which runs the [`crate::OpCode`] instructions in a stack
/// model
pub struct VirtualMachine {
    stack: Stack,
    locals: Vec<Value>,
    used_locals: usize,
    /// the constants of the bytecode
    pub constants: Vec<Value>,
    globals: EnvTable,
}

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
        if cfg!(debug_assertions) {
            eprintln!("{start:?}");
            eprintln!("constants: {:?}", self.constants);
        }

        let mut handlers: Vec<Handler> = vec![];
        let mut frames = vec![Frame {
            bytecode: start,
            ip: 0,
            locals: 0,
        }];

        loop {
            let err = match self.exec(&mut frames, &mut handlers) {
                Ok(()) => return Ok(()),
                Err(e) => e,
            };

            let Some(h) = handlers.pop() else {
                return Err(err);
            };

            frames.truncate(h.frames);
            self.stack.truncate(h.stack);
            self.used_locals = h.used_locals;

            let last = frames.last_mut().unwrap();
            last.locals = h.frame_locals;
            last.ip = h.offset + 1;
            self.push(err.err.into());
        }
    }

    fn exec(
        &mut self,
        frames: &mut Vec<Frame>,
        handlers: &mut Vec<Handler>,
    ) -> InterpretResult<()> {
        while let Some(fi) = frames.len().checked_sub(1) {
            if frames[fi].ip >= frames[fi].bytecode.len() {
                let f = frames.pop().unwrap();
                self.used_locals -= f.locals;
                handlers.retain(|h| h.frames <= frames.len());
                continue;
            }

            let meta = frames[fi].bytecode[frames[fi].ip];
            unsafe {
                LINE = meta.line;
                COLUMN = meta.column;
            }
            let op = meta.opcode;
            self.debug_stack(&op);

            match op {
                OpCode::Try(offset) => handlers.push(Handler {
                    offset,
                    frames: frames.len(),
                    stack: self.stack.len(),
                    used_locals: self.used_locals,
                    frame_locals: frames[fi].locals,
                }),
                OpCode::EndTry => {
                    handlers.pop();
                }

                OpCode::Jmp(o) => {
                    frames[fi].ip = o;
                    continue;
                }
                OpCode::Jmf(o) => {
                    if !self.pop().to_bool() {
                        frames[fi].ip = o;
                        continue;
                    }
                }

                OpCode::Call(arity) => {
                    let fun: GcRef<Fn> = self.pop().get()?;
                    if arity < fun.arity {
                        let mut args = stackvec![];
                        for _ in 0..arity {
                            args.push(self.pop());
                        }
                        self.push(Value::Fn(GcRef::new(fun.apply(&args))));
                    } else {
                        let args = self.call_args(arity, &fun);
                        if arity > fun.arity {
                            raise!(
                                CallError,
                                "Too many arguments passed to function {:?}",
                                fun
                            )?;
                        }
                        match &*fun.body {
                            FnKind::Bytecode(bc) => {
                                frames[fi].ip += 1;
                                for a in args.iter() {
                                    self.push(a.clone());
                                }
                                frames.push(Frame {
                                    bytecode: bc.clone(),
                                    ip: 0,
                                    locals: 0,
                                });
                                continue;
                            }
                            FnKind::Native(p) => self.call_native(*p, Some(args))?,
                        }
                    }
                }

                OpCode::TCall(arity) => {
                    self.valid_tail_call(arity, &frames[fi].bytecode)?;
                    self.used_locals -= frames[fi].locals;
                    frames[fi].locals = 0;
                    frames[fi].ip = 0;
                    handlers.retain(|h| h.frames < frames.len());
                    continue;
                }

                _ => self.run_op(op, &mut frames[fi].locals)?,
            }

            frames[fi].ip += 1;
        }
        Ok(())
    }

    #[inline]
    fn run_op(&mut self, op: OpCode, frame_locals: &mut usize) -> InterpretResult<()> {
        match op {
            OpCode::Nop => (),

            // Stack manipulation
            OpCode::Push(value) => {
                let value = self.constants[value].clone();
                self.push(value);
            }
            OpCode::Pop => {
                self.pop();
            }

            OpCode::Dup => {
                let value = self.pop();
                self.push(value.clone());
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
                let value = self.locals[offset + self.used_locals - *frame_locals].clone();
                self.push(value);
            }
            OpCode::Save(offset) => {
                let value = self.pop();

                if self.used_locals + 1 >= self.locals.capacity() {
                    let cap = self.locals.capacity();
                    self.locals.resize(cap * 2, NIL);
                }

                self.locals[offset + (self.used_locals - *frame_locals)] = value;
                self.used_locals += 1;
                *frame_locals += 1;
            }
            OpCode::Drop(_) => {
                *frame_locals -= 1;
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
                self.push(elem.clone());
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

            // these opcodes are handled by the run function, since they can manipulate the ip
            OpCode::Try(..)
            | OpCode::EndTry
            | OpCode::Jmp(..)
            | OpCode::Jmf(..)
            | OpCode::TCall(..)
            | OpCode::Call(..) => unreachable!(),
        }

        Ok(())
    }

    #[cfg(debug_assertions)]
    /// Debug the values on the stack and in the bytecode
    pub fn debug_stack(&self, instruction: &OpCode) {
        eprintln!("Stack: {:?} ({instruction:?})", self.stack);
    }

    #[cfg(not(debug_assertions))]
    /// Debug the values on the stack and in the bytecode
    pub fn debug_stack(&self, _: &OpCode) {}

    #[inline]
    fn call_args(&mut self, arity: usize, fun: &Fn) -> FnArgs {
        let mut args = stackvec![];

        for i in (1..).take(arity) {
            unsafe { args.insert_at(arity - i, self.pop()) };
        }

        unsafe { args.set_len(arity) };

        for arg in fun.args.iter() {
            args.push(arg.clone());
        }

        args
    }

    #[inline]
    fn call_native(&mut self, fp: NativeFn, args: Option<FnArgs>) -> InterpretResult<()> {
        let args = args.unwrap_or_default().reverse().into();
        let result = fp(self, args);
        self.try_push(result)
    }

    #[inline]
    fn valid_tail_call(&mut self, arity: usize, frame: &Bytecode) -> InterpretResult<()> {
        let fun: GcRef<Fn> = self.pop().get()?;

        match &*fun.body {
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
        self.stack.pop().unwrap().clone()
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
        }
    }
}
