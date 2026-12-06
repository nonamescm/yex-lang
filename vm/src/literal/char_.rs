pub mod methods {
    use crate::{Value, VirtualMachine, error::InterpretResult, literal::TryGet, raise};

    pub fn ord(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
        let char: char = args[0].get()?;
        Ok(Value::Num(char as usize as f64))
    }

    pub fn chr(_: *mut VirtualMachine, args: Vec<Value>) -> InterpretResult<Value> {
        let char_code: usize = args[0].get()?;

        let code = char_code.try_into().ok().and_then(char::from_u32);
        let code = match code {
            Some(ch) => Value::Char(ch),
            None => raise!(ValueError, "Can't convert the number to a char")?,
        };

        Ok(code)
    }
}
