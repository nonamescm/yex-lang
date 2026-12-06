use vm::{OpCode, Symbol, Value, gc::GcRef};

#[derive(Debug, Clone, Copy, Default)]
pub struct Location {
    pub line: usize,
    pub column: usize,
}

use crate::tokens::TokenType;

pub type VarDecl = Symbol;

pub type Path = Vec<Symbol>;

#[derive(Debug, Clone)]
pub enum Pattern {
    Id(VarDecl),
    Lit(Literal),
    Variant(Path, Vec<Pattern>),
    Tuple(Vec<Pattern>),
    List(Box<Self>, Box<Self>),
    EmptyList,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Less,
    LessEq,
    Greater,
    GreaterEq,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    BitAnd,
    BitOr,
    BitXor,
    Shr,
    Shl,
    Eq,
    Ne,
    And,
    Or,
    Is,
}

impl<'a> From<BinOp> for &'a [OpCode] {
    fn from(op: BinOp) -> &'a [OpCode] {
        match op {
            BinOp::Less => &[OpCode::Less],
            BinOp::LessEq => &[OpCode::LessEq],
            BinOp::Greater => &[OpCode::LessEq, OpCode::Not],
            BinOp::GreaterEq => &[OpCode::Less, OpCode::Not],
            BinOp::Add => &[OpCode::Add],
            BinOp::Sub => &[OpCode::Sub],
            BinOp::Mul => &[OpCode::Mul],
            BinOp::Div => &[OpCode::Div],
            BinOp::Rem => &[OpCode::Rem],
            BinOp::BitAnd => &[OpCode::BitAnd],
            BinOp::BitOr => &[OpCode::BitOr],
            BinOp::BitXor => &[OpCode::Xor],
            BinOp::Shr => &[OpCode::Shr],
            BinOp::Shl => &[OpCode::Shl],
            BinOp::Eq => &[OpCode::Eq],
            BinOp::Ne => &[OpCode::Eq, OpCode::Not],
            BinOp::Is => &[OpCode::Rev, OpCode::Type, OpCode::Eq],
            BinOp::And | BinOp::Or => unreachable!(),
        }
    }
}

impl TryFrom<TokenType> for BinOp {
    type Error = ();

    fn try_from(t: TokenType) -> Result<Self, Self::Error> {
        match t {
            TokenType::Less => Ok(BinOp::Less),
            TokenType::LessEq => Ok(BinOp::LessEq),
            TokenType::Greater => Ok(BinOp::Greater),
            TokenType::GreaterEq => Ok(BinOp::GreaterEq),
            TokenType::Add => Ok(BinOp::Add),
            TokenType::Sub => Ok(BinOp::Sub),
            TokenType::Mul => Ok(BinOp::Mul),
            TokenType::Div => Ok(BinOp::Div),
            TokenType::Rem => Ok(BinOp::Rem),
            TokenType::BitAnd => Ok(BinOp::BitAnd),
            TokenType::BitOr => Ok(BinOp::BitOr),
            TokenType::BitXor => Ok(BinOp::BitXor),
            TokenType::Shr => Ok(BinOp::Shr),
            TokenType::Shl => Ok(BinOp::Shl),
            TokenType::Eq => Ok(BinOp::Eq),
            TokenType::Ne => Ok(BinOp::Ne),
            TokenType::And => Ok(BinOp::And),
            TokenType::Or => Ok(BinOp::Or),
            _ => Err(()),
        }
    }
}

#[derive(Debug, Copy, Clone)]
pub enum UnOp {
    Not,
    Neg,
}

impl TryFrom<TokenType> for UnOp {
    type Error = ();

    fn try_from(t: TokenType) -> Result<Self, Self::Error> {
        match t {
            TokenType::Not => Ok(UnOp::Not),
            TokenType::Sub => Ok(UnOp::Neg),
            _ => Err(()),
        }
    }
}

impl<'a> From<UnOp> for &'a [OpCode] {
    fn from(op: UnOp) -> &'a [OpCode] {
        match op {
            UnOp::Not => &[OpCode::Not],
            UnOp::Neg => &[OpCode::Neg],
        }
    }
}

#[derive(Debug)]
pub struct MatchArm {
    pub cond: Pattern,
    pub body: Box<Expr>,
    pub guard: Option<Box<Expr>>,
    pub location: Location,
}

impl MatchArm {
    pub fn new(cond: Pattern, body: Expr, guard: Option<Expr>, line: usize, column: usize) -> Self {
        Self {
            cond,
            body: Box::new(body),
            guard: guard.map(Box::new),
            location: Location { line, column },
        }
    }
}

#[derive(Debug)]
pub enum Bind {
    Let(LetBind),
    Def(DefBind),
}

#[derive(Debug)]
pub struct LetBind {
    pub bind: Pattern,
    pub value: Box<Expr>,
}

#[derive(Debug)]
pub struct Lambda {
    pub args: Vec<Pattern>, // specifies the arguments name and types
    pub body: Box<Expr>,    // the function body
    pub where_: Vec<Bind>,
}

#[derive(Debug)]
pub enum ExprKind {
    Do {
        body: Box<Expr>,
        next: Box<Expr>,
    },

    If {
        cond: Box<Expr>,
        then: Box<Expr>,
        else_: Box<Expr>,
    },

    Let {
        binds: Vec<LetBind>,
        body: Box<Expr>,
    },

    Def {
        bind: DefBind,
        body: Box<Expr>,
    },

    Match {
        expr: Box<Expr>,
        arms: Vec<MatchArm>,
    },

    Lambda(Lambda),

    App {
        callee: Box<Expr>,
        args: Vec<Expr>,
        tail: bool,
    },

    MethodRef {
        ty: Box<Expr>,
        method: VarDecl,
    },

    Var(Symbol),
    Lit(Literal),
    List(Vec<Expr>),

    Binary {
        left: Box<Expr>,
        op: BinOp,
        right: Box<Expr>,
    },
    Cons {
        head: Box<Expr>,
        tail: Box<Expr>,
    },

    UnOp(UnOp, Box<Expr>),

    Try {
        body: Box<Expr>,
        bind: VarDecl,
        rescue: Box<Expr>,
    },

    Tuple(Vec<Expr>),
}

#[derive(Debug, Clone)]
pub enum Literal {
    Num(f64),
    Str(String),
    Bool(bool),
    Sym(Symbol),
    Char(char),
    Unit,
}

impl PartialEq<Value> for Literal {
    fn eq(&self, other: &Value) -> bool {
        match (self, other) {
            (Literal::Num(a), Value::Num(b)) => a == b,
            (Literal::Str(a), Value::Str(b)) => a == &**b,
            (Literal::Bool(a), Value::Bool(b)) => a == b,
            (Literal::Sym(a), Value::Sym(b)) => *a == **b,
            (Literal::Unit, Value::Nil) => true,
            (Literal::Char(c), Value::Char(d)) => c == d,
            _ => false,
        }
    }
}

impl From<Literal> for Value {
    fn from(lit: Literal) -> Value {
        match lit {
            Literal::Char(c) => Value::Char(c),
            Literal::Num(n) => Value::Num(n),
            Literal::Str(s) => Value::Str(GcRef::new(s)),
            Literal::Bool(b) => Value::Bool(b),
            Literal::Sym(s) => Value::Sym(s.into()),
            Literal::Unit => Value::Nil,
        }
    }
}

#[derive(Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub location: Location,
}

impl Expr {
    #[must_use]
    pub fn new(kind: ExprKind, line: usize, column: usize) -> Self {
        Expr {
            kind,
            location: Location { line, column },
        }
    }

    #[must_use]
    pub fn line(&self) -> usize {
        self.location.line
    }

    #[must_use]
    pub fn column(&self) -> usize {
        self.location.column
    }
}

impl Default for Expr {
    fn default() -> Self {
        Expr {
            kind: ExprKind::Lit(Literal::Unit),
            location: Location { line: 0, column: 0 },
        }
    }
}

#[derive(Debug)]
pub struct Stmt {
    pub kind: StmtKind,
    pub location: Location,
}

impl Stmt {
    #[must_use]
    pub fn new(kind: StmtKind, line: usize, column: usize) -> Self {
        Stmt {
            kind,
            location: Location { line, column },
        }
    }
}

#[derive(Debug)]
pub struct DefBind {
    pub value: Lambda,
    pub bind: VarDecl,
}

#[derive(Debug)]
pub enum StmtKind {
    Def(DefBind),
    Let {
        bind: Pattern,
        value: Expr,
    },
    Type {
        name: VarDecl,
        variants: Vec<(VarDecl, Vec<VarDecl>)>,
        members: Vec<DefBind>,
    },
}
