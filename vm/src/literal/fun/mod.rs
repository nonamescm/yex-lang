use crate::{
    Bytecode, OpCodeMetadata, Value, VirtualMachine, debug, error::InterpretResult, gc::GcRef,
};
pub type NativeFn = fn(*mut VirtualMachine, Vec<Value>) -> InterpretResult<Value>;
pub type FnArgs = [Value];

#[derive(Debug, Clone)]
/// The kind of a function.
pub enum FnKind {
    /// A native function.
    Native(NativeFn),
    /// A function defined in the source code.
    Bytecode(GcRef<[OpCodeMetadata]>),
}

impl Copy for FnKind {}

impl PartialEq for FnKind {
    fn eq(&self, other: &Self) -> bool {
        use FnKind::{Bytecode, Native};
        match (self, other) {
            (Native(f), Native(g)) => std::ptr::fn_addr_eq(*f, *g),
            (Bytecode(f), Bytecode(g)) => std::ptr::addr_eq(f.inner.as_ptr(), g.inner.as_ptr()),
            _ => false,
        }
    }
}

#[derive(PartialEq, Clone, Copy, Debug)]
/// Yex function struct
pub struct Fn {
    /// The number of argument the function receives
    pub arity: usize,
    /// The function body
    pub body: FnKind,
    /// The function Arguments
    pub args: GcRef<FnArgs>,
}

impl Fn {
    /// Create a new function
    #[must_use]
    pub fn new_bt(arity: usize, body: Bytecode) -> Self {
        Self {
            arity,
            body: FnKind::Bytecode(body),
            args: GcRef::from_vec(vec![]),
        }
    }

    /// Create a new native function
    pub fn new_native(arity: usize, native: NativeFn) -> Self {
        Self {
            arity,
            body: FnKind::Native(native),
            args: GcRef::from_vec(vec![]),
        }
    }

    /// Apply the function to the given arguments
    #[must_use]
    pub fn apply(&self, app: &FnArgs) -> Self {
        let mut args = Vec::new();
        for arg in app.iter().rev().chain(self.args.iter()) {
            args.push(*arg);
        }

        debug!("{args:#?}");

        Fn {
            arity: self.arity - app.len(),
            body: self.body,
            args: GcRef::from_vec(args),
        }
    }

    /// Checks if the function is a native function
    #[must_use]
    pub fn is_native(&self) -> bool {
        matches!(self.body, FnKind::Native(_))
    }

    /// Checks if the function is a bytecode function
    #[must_use]
    pub fn is_bytecode(&self) -> bool {
        matches!(self.body, FnKind::Bytecode(_))
    }
}

impl std::fmt::Display for Fn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<fun({})>", self.arity)
    }
}
