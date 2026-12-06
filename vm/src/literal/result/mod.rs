use crate::{
    Symbol, Tuple, Value, VirtualMachine, YexModule, error::InterpretResult, gc::GcRef,
    literal::tagged::Tagged,
};

#[must_use]
pub fn ok(args: Vec<Value>) -> Value {
    let this: GcRef<YexModule> = GcRef::new(YexModule::default());
    let tup = Tuple(GcRef::from_vec(args));
    Value::Tagged(GcRef::new(Tagged {
        module: this,
        name: Symbol::from("Result.ok"),
        tuple: tup,
    }))
}

#[must_use]
pub fn fail(args: Vec<Value>) -> Value {
    let this: GcRef<YexModule> = GcRef::new(YexModule::default());
    let tup = Tuple(GcRef::from_vec(args));
    Value::Tagged(GcRef::new(Tagged {
        module: this,
        name: Symbol::from("Result.fail"),
        tuple: tup,
    }))
}

pub fn vm_ok(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    Ok(ok(args))
}

pub fn vm_fail(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
    Ok(fail(args))
}
