use std::{
    any::Any,
    cmp::Ordering,
    mem,
    ops::{Add, BitAnd, BitOr, BitXor, Div, Mul, Neg, Not, Rem, Shl, Shr, Sub},
};

//pub mod file;
pub mod char_;
pub mod ffi;
pub mod fun;
pub mod list;
pub mod result;
pub mod str;
pub mod symbol;
pub mod tagged;
pub mod tuple;
pub mod yexmodule;

use crate::{
    FnKind, VirtualMachine, debug, error::InterpretResult, gc::GcRef, literal::tagged::Tagged,
    raise,
};

use fun::Fn;
use list::List;
use symbol::Symbol;
use yexmodule::YexModule;

use self::{
    ffi::{Ffi, userdata::UserData},
    symbol::YexSymbol,
    tuple::Tuple,
};

pub fn show(_: *mut VirtualMachine, x: Vec<Value>) -> InterpretResult<String> {
    match &x[0] {
        Value::Char(c) => Ok(format!("'{c}'")),
        Value::Sym(s) => Ok(s.to_string()),
        Value::Str(s) => Ok(s.to_string()),
        Value::List(l) => Ok(l.to_string()),
        Value::Tuple(t) => Ok(t.to_string()),
        tag @ Value::Tagged(..) => Ok(tag.to_string()),
        Value::Num(n) => Ok(n.to_string()),
        Value::Bool(b) => Ok(b.to_string()),
        Value::FFI(f) => Ok(f.to_string()),
        Value::UserData(u) => Ok(format!("<userdata({:?})>", u.type_id())),
        Value::Fn(f) => Ok(format!("fn({})", f.arity)),
        Value::Nil => Ok("nil".to_string()),
        Value::Module(m) => Ok(format!("type '{}'", m.name.as_str())),
    }
}

#[must_use]
pub fn nil() -> Value {
    Value::Nil
}

impl From<Vec<Value>> for Value {
    fn from(vec: Vec<Value>) -> Self {
        Value::Tuple(Tuple::from(vec))
    }
}

impl From<Tuple> for Value {
    fn from(tup: Tuple) -> Self {
        Value::Tuple(tup)
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Value::Bool(b)
    }
}

impl From<f64> for Value {
    fn from(i: f64) -> Self {
        Value::Num(i)
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Value::Str(GcRef::new(s))
    }
}

impl From<Symbol> for Value {
    fn from(s: Symbol) -> Self {
        Value::Sym(s.into())
    }
}

impl From<YexModule> for Value {
    fn from(y: YexModule) -> Self {
        Value::Module(GcRef::new(y))
    }
}

impl From<List> for Value {
    fn from(l: List) -> Self {
        Value::List(l)
    }
}

impl From<Fn> for Value {
    fn from(f: Fn) -> Self {
        Value::Fn(f)
    }
}

/// Immediate values that can be consumed
#[derive(Debug, PartialEq, Default, Copy, Clone)]
pub enum Value {
    /// float-precision numbers
    Num(f64),
    /// Strings
    Str(GcRef<String>),
    /// Char
    Char(char),
    /// erlang-like atoms
    Sym(YexSymbol),
    /// Booleans
    Bool(bool),
    /// Fnctions
    Fn(Fn),
    /// Yex lists
    List(List),
    /// Yex user-defined types
    Module(GcRef<YexModule>),
    /// Tuples
    Tuple(Tuple),
    /// Tagged tuples
    Tagged(GcRef<Tagged>),
    /// FFI User Data
    UserData(UserData),
    /// External Libraries
    FFI(GcRef<Ffi>),
    /// null
    #[default]
    Nil,
}

impl Value {
    /// checks if the constant is `nil`
    #[must_use]
    pub fn is_nil(&self) -> bool {
        self == &Self::Nil
    }

    /// Returns the size of `self`
    #[must_use]
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        match self {
            Value::List(xs) => xs.len(),
            Value::Num(_) => mem::size_of::<f64>(),
            Value::Sym(_) => mem::size_of::<Symbol>(),
            Value::Char(_) => mem::size_of::<char>(),
            Value::Str(s) => s.len(),
            Value::Fn(f) => mem::size_of_val(f),
            Value::Bool(_) => mem::size_of::<bool>(),
            Value::Module(t) => mem::size_of_val(t),
            Value::Tuple(t) => t.len(),
            Value::Tagged(tagged) => tagged.tuple.len(),
            Value::FFI(f) => mem::size_of_val(f),
            Value::UserData(d) => mem::size_of_val(d),
            Value::Nil => 4,
        }
    }

    /// Compares the left and the right value
    pub fn ord_cmp(&self, rhs: &Self) -> InterpretResult<Ordering> {
        let (left, right) = match (self, rhs) {
            (Self::Num(left), Self::Num(right)) => (left, right),
            (l, r) => raise!(TypeError, "cmp not supported with '{}' and '{}'", l, r)?,
        };

        match left.partial_cmp(right) {
            Some(ord) => Ok(ord),
            None => raise!(TypeError, "Cannot compare '{}' and '{}'", left, right),
        }
    }

    /// Convert the constant to a boolean
    #[must_use]
    pub fn to_bool(&self) -> bool {
        use Value::{
            Bool, Char, FFI, Fn, List, Module, Nil, Num, Str, Sym, Tagged, Tuple, UserData,
        };

        match self {
            Bool(b) => *b,
            Str(s) => !s.is_empty(),
            Num(n) => *n != 0.0,
            List(xs) => !xs.is_empty(),
            Char(_) | Sym(_) | Module(_) | Tuple(_) | Tagged(..) => true,
            Nil | Fn(_) | FFI(_) | UserData(_) => false,
        }
    }

    /// returns the type of the value
    #[must_use]
    pub fn type_of(&self) -> GcRef<YexModule> {
        use Value::{
            Bool, Char, FFI, Fn, List, Module, Nil, Num, Str, Sym, Tagged, Tuple, UserData,
        };

        match self {
            Module(t) => return *t,
            Tagged(tag) => return tag.module,
            _ => {}
        }

        let ty = match self {
            List(_) => YexModule::list(),
            Fn(_) => YexModule::fun(),
            Num(_) => YexModule::num(),
            Str(_) => YexModule::str(),
            Bool(_) => YexModule::bool(),
            Nil => YexModule::nil(),
            Sym(_) => YexModule::sym(),
            Tuple(_) => YexModule::tuple(),
            FFI(_) => YexModule::ffi(),
            Char(_) => YexModule::char(),
            Module(_) | UserData(_) | Tagged(..) => unreachable!(),
        };

        GcRef::new(ty)
    }

    pub fn mark_children(&mut self) {
        match self {
            Value::Nil | Value::Num(_) | Value::Bool(_) | Value::Sym(_) | Value::Char(_) => {}
            Value::Str(s) => {
                s.mark();
            }
            Value::List(xs) => xs.mark_children(),
            Value::Fn(f) => {
                debug!(
                    "(fn address = {:?}) (arg address = {:p}) Args: {:?}",
                    f.body,
                    f.args.inner(),
                    &*f.args
                );
                for mut arg in f.args.iter().copied() {
                    arg.mark_children();
                }
                f.args.mark();
                if let FnKind::Bytecode(mut code) = f.body {
                    debug!("MARKING FUNCTION BYTECODE :: {:#?}", code);
                    code.mark();
                }
            }
            Value::Tuple(tuple) => {
                tuple.0.mark();

                for value in tuple.0.iter() {
                    let mut value = *value;
                    value.mark_children();
                }
            }
            Value::Tagged(tag) => {
                tag.mark();

                let mut module = tag.module;
                let mut tuple = tag.tuple;
                module.mark();
                tuple.0.mark();

                for value in tuple.0.iter() {
                    let mut value = *value;
                    value.mark_children();
                }
            }

            Value::Module(m) => {
                m.mark();
                for (_, mut value) in m.as_ref().fields.iter() {
                    value.mark_children();
                }
            }

            Value::FFI(f) => {
                f.mark();
            }

            Value::UserData(u) => {
                u.0.mark();
            }
        }
    }
}

type ConstantErr = InterpretResult<Value>;

impl From<Value> for bool {
    fn from(o: Value) -> Self {
        o.to_bool()
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use Value::{
            Bool, Char, FFI, Fn, List, Module, Nil, Num, Str, Sym, Tagged, Tuple, UserData,
        };
        let tk = match self {
            Fn(f) => format!("fn({})", f.arity),
            Nil => "nil".to_string(),
            List(xs) => format!("{}", *xs),
            Str(s) => "\"".to_owned() + s + "\"",
            Sym(s) => format!("{s}"),
            Num(n) => n.to_string(),
            Char(c) => c.to_string(),
            Module(t) => format!("type '{}'", t.name),
            Tuple(t) => format!("{t}"),
            UserData(u) => format!("<userdata({:?})>", u.type_id()),
            FFI(f) => f.to_string(),
            Tagged(tagged) => {
                write!(f, "({}", tagged.name.as_str())?;
                for item in tagged.tuple.0.iter() {
                    write!(f, " {item}")?;
                }
                write!(f, ")")?;

                return Ok(());
            }
            Bool(b) => b.to_string(),
        };
        write!(f, "{tk}")
    }
}

macro_rules! impl_numeric {
    ($($t:ident $op:tt $fn:ident);+$(;)?) => {
        $(
            impl $t for Value {
                type Output = ConstantErr;

                fn $fn(self, rhs: Self) -> Self::Output {
                    match (self, rhs) {
                        (Self::Num(x), Self::Num(y)) => Ok(Self::Num(x $op y)),
                        (Self::Str(x), Self::Str(y)) => Ok(Self::Str(GcRef::new(x.to_string() + &y))),
                        (Self::Str(s), Self::Char(c)) => {
                            let mut s = s.to_string();
                            s.push(c);
                            Ok(Self::Str(GcRef::new(s)))
                        }
                        (Self::Char(c), Self::Str(s)) => {
                            let mut s = s.to_string();
                            s.insert(0, c);
                            Ok(Self::Str(GcRef::new(s)))
                        }
                        (l, r) => raise!(TypeError, "Cannot apply '{}' operator between '{}' and '{}'", stringify!($t), l, r),
                    }
                }
            }
        )+
    }
}

impl_numeric!(
    Add + add;
    Sub - sub;
    Mul * mul;
    Div / div;
    Rem % rem;
);

macro_rules! impl_bit {
    ($($t:ident $op:tt $opname:literal $fn:ident);+ $(;)? ) => {
        $(
            impl $t for Value {
                type Output = ConstantErr;

                fn $fn(self, rhs: Self) -> Self::Output {
                    match (self, rhs) {
                        (Self::Num(x), Self::Num(y)) if x.fract() == 0.0 && y.fract() == 0.0 => Ok(Self::Num(((x as u64) $op (y as u64)) as f64)),
                        (Self::Str(x), Self::Str(y)) => Ok(Self::Str(GcRef::new(x.to_string() + &y))),
                        (l, r) => raise!(TypeError, "Cannot apply '{}' operator between '{}' and '{}'", $opname, l, r),
                    }
                }
            }
        )+
    }
}

impl_bit!(
    BitAnd & "&&&" bitand;
    BitOr | "|||" bitor;
    BitXor ^ "^^^" bitxor;
    Shl << "<<<" shl;
    Shr >> ">>>" shr;
);

impl Neg for Value {
    type Output = ConstantErr;

    fn neg(self) -> Self::Output {
        match self {
            Self::Num(n) => Ok(Self::Num(-n)),
            _ => raise!(TypeError, "Cannot apply '-' operator on '{}'", self),
        }
    }
}

impl Not for Value {
    type Output = Value;

    fn not(self) -> Self::Output {
        Self::Bool(!self.to_bool())
    }
}

pub trait TryGet<T> {
    fn get(&self) -> InterpretResult<T>;
}

macro_rules! impl_get {
    ($to:ty: $pattern:tt) => {
        impl TryGet<$to> for Value {
            #[inline(always)]
            fn get(&self) -> InterpretResult<$to> {
                match self {
                    Self::$pattern(x) => Ok(x.clone()),
                    _ => crate::raise!(TypeError, "Unexpected type '{}', expected type was '{}'", self.type_of().name, stringify!($pattern)),
                }
            }
        }
    };
    ($to:ty: $pattern:ident($($tt: tt)*) => $parse_expr:expr) => {
        impl TryGet<$to> for Value {
            #[inline(always)]
            fn get(&self) -> InterpretResult<$to> {
                use Value::*;
                match self {
                    $pattern($($tt)+) => Ok($parse_expr),
                    _ => crate::raise!(TypeError, "Unexpected type '{}', expected type was '{}'", self.type_of().name, stringify!($pattern)),
                }
            }
        }
    };
}

impl_get!(char: Char);
impl_get!(String: Str (s) => s.to_string());
impl_get!(f64: Num);
impl_get!(bool: Bool);
impl_get!(GcRef<YexModule>: Module);
impl_get!(Fn: Fn);
impl_get!(Symbol: Sym(s) => s.0);
impl_get!(List: List);
impl_get!(GcRef<Ffi>: FFI);
impl_get!(UserData: UserData);
impl_get!(Tuple: Tuple);
impl_get!(GcRef<Tagged>: Tagged(t) => *t);
impl_get!(usize: Num(n) => {
    if n.fract() != 0.0 || n.is_nan() || n.is_infinite() || *n < 0.0 {
        return crate::raise!(ValueError, "Expected a positive integer, got '{}'", n);
    }

    n.round() as usize
});

impl_get!(isize: Num(n) => {
    if n.fract() != 0.0 || n.is_nan() || n.is_infinite() {
        return crate::raise!(ValueError, "Expected an integer, got '{}'", n);
    }

    n.round() as isize
});
