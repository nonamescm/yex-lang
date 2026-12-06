#[derive(Debug, PartialEq, Clone, Default)]
pub enum TokenType {
    // Literals
    Num(f64),
    Str(String),
    Sym(vm::Symbol),
    Name(vm::Symbol),
    Char(char),
    True,
    False,
    Nil,

    // Keywords
    If,
    Else,
    Then,
    Def,
    Let,
    In,
    Fn,
    Type,
    Match,
    With,
    Where,
    End,
    Try,
    Rescue,
    Is,
    Do,

    // mathematical operators
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Greater,
    GreaterEq,
    Less,
    LessEq,
    Assign,
    Cons,

    // bitwise
    BitOr,
    BitAnd,
    BitXor,
    Shr, // right-shift
    Shl, // left-shift

    // logical operators
    And,
    Or,
    Not,

    // Symbol
    Lparen,
    Rparen,
    Lbrack,
    Rbrack,
    Lbrace,
    Rbrace,
    Comma,
    Colon,
    Semicolon,
    Seq,
    Arrow,
    FatArrow,
    Dot,
    Pipe,
    Bar,

    #[default]
    Eof,
}

impl std::fmt::Display for TokenType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let res = match self {
            Self::Num(n) => n.to_string(),
            Self::Str(s) => "\"".to_owned() + s + "\"",
            Self::Sym(s) => format!(":{s}"),
            Self::Name(v) => format!("{v}"),
            Self::Char(c) => format!("{c}"),
            Self::True => "true".to_string(),
            Self::False => "false".to_string(),
            Self::Nil => "nil".into(),

            Self::If => "if".into(),
            Self::Else => "else".into(),
            Self::Then => "then".into(),
            Self::Def => "def".into(),
            Self::Let => "let".into(),
            Self::In => "in".into(),
            Self::Fn => "fn".into(),
            Self::Type => "type".into(),
            Self::Match => "match".into(),
            Self::With => "with".into(),
            Self::Where => "where".into(),
            Self::End => "end".into(),
            Self::Try => "try".into(),
            Self::Rescue => "rescue".into(),
            Self::Is => "is".into(),
            Self::Do => "do".into(),

            Self::Add => '+'.into(),
            Self::Sub => '-'.into(),
            Self::Mul => '*'.into(),
            Self::Div => '/'.into(),
            Self::Rem => '%'.into(),
            Self::Eq => "==".into(),
            Self::Ne => "!=".into(),
            Self::Greater => ">".into(),
            Self::GreaterEq => ">=".into(),
            Self::Less => "<".into(),
            Self::LessEq => "<=".into(),
            Self::Assign => '='.into(),
            Self::Cons => "::".into(),
            Self::Dot => '.'.into(),

            Self::BitAnd => "&&&".into(),
            Self::BitOr => "|||".into(),
            Self::BitXor => "^^^".into(),
            Self::Shr => ">>>".into(),
            Self::Shl => "<<<".into(),

            Self::And => "&&".into(),
            Self::Or => "||".into(),
            Self::Not => "!".into(),

            Self::Lparen => '('.into(),
            Self::Rparen => ')'.into(),
            Self::Lbrack => '['.into(),
            Self::Rbrack => ']'.into(),
            Self::Lbrace => '{'.into(),
            Self::Rbrace => '}'.into(),
            Self::Comma => ','.into(),
            Self::Colon => ':'.into(),
            Self::Semicolon => ';'.into(),
            Self::Seq => ">>".into(),
            Self::Arrow => "->".into(),
            Self::FatArrow => "=>".into(),
            Self::Pipe => "|>".into(),
            Self::Bar => '|'.into(),

            Self::Eof => "<eof>".into(),
        };

        write!(f, "{res}")
    }
}

pub fn fetch_keyword<T: AsRef<str>>(word: T) -> Option<TokenType> {
    match word.as_ref() {
        "if" => Some(TokenType::If),
        "else" => Some(TokenType::Else),
        "then" => Some(TokenType::Then),
        "def" => Some(TokenType::Def),
        "let" => Some(TokenType::Let),
        "in" => Some(TokenType::In),
        "true" => Some(TokenType::True),
        "false" => Some(TokenType::False),
        "nil" => Some(TokenType::Nil),
        "fn" => Some(TokenType::Fn),
        "type" => Some(TokenType::Type),
        "match" => Some(TokenType::Match),
        "with" => Some(TokenType::With),
        "where" => Some(TokenType::Where),
        "end" => Some(TokenType::End),
        "try" => Some(TokenType::Try),
        "rescue" => Some(TokenType::Rescue),
        "is" => Some(TokenType::Is),
        "do" => Some(TokenType::Do),
        _ => None,
    }
}

#[derive(Debug, PartialEq, Clone)]
pub struct Token {
    pub line: usize,
    pub column: usize,
    #[allow(clippy::struct_field_names)]
    pub token: TokenType,
}

impl Default for Token {
    fn default() -> Self {
        Self {
            line: 0,
            column: 0,
            token: TokenType::Eof,
        }
    }
}
