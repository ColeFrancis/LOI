// Copyright 2026 Cole Francis
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! # core
//!
//! Lexer takes a string slice (the entire code) and becomes an iterator over tokens
//!
//! ## Invariants
//!
//! - All errors in parsing potential tokens result in an Invalid token
//! - The last token must be EoF
//! - All keywords turned into individual tokens
//! - All unknown strings turned into idents
//! - If a valid number has one decimal it becomes a Float, otherwise it is an int
//! - Tabs count as 4 spaces in span.col
//! - Integers so large they cannot be parsed result in an invald num token
//! - Idents must begin with a letter or underscore
//!
//! Author: Cole Francis

use super::Lexer;
use super::token::{Token, TokenKind};

use crate::compiler::{
    error_handling::diagnostics::{Diagnostic, Diagnostics},
    error_handling::span::Span,
};

impl<'a> Lexer<'a> {
    pub fn new(code: &'a str, diagnostics: &'a mut Diagnostics) -> Self {
        Self {
            input: code.as_bytes(),
            pos: 0,
            curr_line: 1,
            curr_col: 0,
            done: false,
            diagnostics,
        }
    }

    fn next(&mut self) -> Option<u8> {
        let c = self.input.get(self.pos).copied();
        if c.is_some() {
            self.pos += 1;
            self.curr_col += 1;
        }
        c
    }

    fn peek(&self) -> Option<u8> {
        self.input.get(self.pos).copied()
    }

    pub fn tokenize(mut self) -> Vec<Token> {
        let mut tokens = Vec::new();

        while let Some(token) = self.next_token() {
            tokens.push(token);
        }

        tokens
    }

    fn next_token(&mut self) -> Option<Token> {
        while let Some(c) = self.next() {
            let line = self.curr_line;
            let col = self.curr_col;
            match c {
                // Whitespace
                b' ' | b'\r' => continue,

                b'\t' => {
                    self.curr_col += 3;
                    continue;
                }

                b'\n' => {
                    self.curr_line += 1;
                    self.curr_col = 0;
                    continue;
                }

                // Comments
                b'/' => {
                    if let Some(token) = self.handle_slash() {
                        return Some(Token::new(token, line, col));
                    }
                    continue;
                }

                // Keywords and Identifiers
                b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                    let kind = self.handle_letter_underscore(c);

                    return Some(Token::new(kind, line, col));
                }

                // Literals
                b'0'..=b'9' => {
                    let kind = self.handle_number(c, line, col);

                    return Some(Token::new(kind, line, col));
                }

                // Punctuation
                b':' => {
                    if self.peek() == Some(b'=') {
                        self.next();
                        return Some(Token::new(TokenKind::Connect, line, col));
                    } else {
                        return Some(Token::new(TokenKind::Colon, line, col));
                    }
                }
                b';' => return Some(Token::new(TokenKind::Semicolon, line, col)),
                b',' => return Some(Token::new(TokenKind::Comma, line, col)),
                b'.' => return Some(Token::new(TokenKind::Period, line, col)),

                b'(' => return Some(Token::new(TokenKind::LParen, line, col)),
                b')' => return Some(Token::new(TokenKind::RParen, line, col)),
                b'{' => return Some(Token::new(TokenKind::LBrace, line, col)),
                b'}' => return Some(Token::new(TokenKind::RBrace, line, col)),
                b'[' => return Some(Token::new(TokenKind::LSquare, line, col)),
                b']' => return Some(Token::new(TokenKind::RSquare, line, col)),

                // Operators
                b'>' => {
                    if self.peek() == Some(b'=') {
                        self.next();
                        return Some(Token::new(TokenKind::Ge, line, col));
                    } else {
                        return Some(Token::new(TokenKind::Gt, line, col));
                    }
                }
                b'<' => {
                    if self.peek() == Some(b'=') {
                        self.next();
                        return Some(Token::new(TokenKind::Le, line, col));
                    } else {
                        return Some(Token::new(TokenKind::Lt, line, col));
                    }
                }
                b'-' => {
                    if self.peek() == Some(b'>') {
                        self.next();
                        return Some(Token::new(TokenKind::Arrow, line, col));
                    } else {
                        return Some(Token::new(TokenKind::Minus, line, col));
                    }
                }
                b'=' => {
                    if self.peek() == Some(b'=') {
                        self.next();
                        return Some(Token::new(TokenKind::Eq, line, col));
                    } else {
                        return Some(Token::new(TokenKind::Equals, line, col));
                    }
                }
                b'!' => {
                    if self.next() == Some(b'=') {
                        return Some(Token::new(TokenKind::Ne, line, col,));
                    } else {
                        return None;
                    }
                }
                b'+' => return Some(Token::new(TokenKind::Plus, line, col)),
                b'*' => return Some(Token::new(TokenKind::Asterisk, line, col)),
                b'^' => return Some(Token::new(TokenKind::Caret, line, col)),
                b'%' => return Some(Token::new(TokenKind::Mod, line, col)),
                b'~' => return Some(Token::new(TokenKind::BitNot, line, col)),
                b'|' => return Some(Token::new(TokenKind::Pipe, line, col)),
                b'&' => return Some(Token::new(TokenKind::Ampersand, line, col)),

                b'@' => return Some(Token::new(TokenKind::At, line, col)),

                // Unknown
                _ => {
                    self.diagnostics.error(Diagnostic::UnknownToken {
                        lexeme: (c as char).to_string(),
                        span: Span { line, col },
                    });
                    return Some(Token::new(TokenKind::ErrorToken, line, col));
                }
            }
        }

        if self.done {
            None
        } else {
            self.done = true;
            Some(Token::new(TokenKind::Eof, self.curr_line, self.curr_col))
        }
    }

    // Comments, slash token
    fn handle_slash(&mut self) -> Option<TokenKind> {
        match self.peek() {
            // Single line comment
            Some(b'/') => {
                self.next();

                while let Some(c) = self.next() {
                    if c == b'\n' {
                        self.curr_line += 1;
                        self.curr_col = 0;
                        break;
                    }
                }

                None
            }
            // Multi-line comment
            Some(b'*') => {
                self.next();

                while let Some(c) = self.next() {
                    if c == b'\n' {
                        self.curr_line += 1;
                        self.curr_col = 0;
                    }
                    if c == b'*' && self.peek() == Some(b'/') {
                        self.next();
                        return None;
                    }
                }

                None
            }
            // Slash token
            _ => {
                Some(TokenKind::Slash)
            }
        }
    }

    // Keywords, Identifiers
    fn handle_letter_underscore(&mut self, first: u8) -> TokenKind {
        let mut buf = String::new();
        buf.push(first as char);

        while let Some(c) = self.peek() {
            match c {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_' => {
                    buf.push(c as char);
                    self.next();
                }
                _ => break,
            }
        }

        match buf.as_str() {
            "seed" => TokenKind::Seed,
            "ent_t" => TokenKind::Ent_t,
            "rel_t" => TokenKind::Rel_t,
            "net" => TokenKind::NetToken,
            "cases" => TokenKind::Cases,
            "sample" => TokenKind::Sample,
            "input" => TokenKind::Input,
            "output" => TokenKind::Output,
            "entity" => TokenKind::Ent,
            "init" => TokenKind::Init,
            "for" => TokenKind::For,
            "in" => TokenKind::In,
            "let" => TokenKind::Let,
            "Bool" => TokenKind::Bool,
            "Impulse" => TokenKind::Impulse,
            "Float" => TokenKind::Float,
            "Complex" => TokenKind::Complex,
            "Int" => TokenKind::Int,
            "Mod" => TokenKind::Mod,
            "uniform" => TokenKind::Uniform,
            "normal" => TokenKind::Normal,
            "true" => TokenKind::BoolLiteral(true),
            "false" => TokenKind::BoolLiteral(false),
            "exp" => TokenKind::Exp,
            "ln" => TokenKind::Ln,
            "floor" => TokenKind::Floor,
            "abs" => TokenKind::Abs,
            "arg" => TokenKind::Arg,
            "real" => TokenKind::Real,
            "imag" => TokenKind::Imag,
            "conj" => TokenKind::Conj,
            "i" => TokenKind::ComplexLiteral(0.0, 1.0),
            "_" => TokenKind::Underscore,
            _ => TokenKind::Ident(buf),
        }
    }

    // Literals
    fn handle_number(&mut self, first: u8, line: usize, col: usize) -> TokenKind {
        let mut buf = String::new();
        buf.push(first as char);

        let mut is_valid = true;
        let mut is_float = false;
        let mut is_complex = false;
        let mut has_exponent = false;

        while let Some(c) = self.peek() {
            match c {
                b'0'..=b'9' if !is_complex => {
                    buf.push(c as char);
                    self.next();
                }

                b'.' if !is_float && !has_exponent && !is_complex => {
                    is_float = true;
                    buf.push('.');
                    self.next();
                }

                b'.' if is_float => {
                    is_valid = false;
                    buf.push('.');
                    self.next();
                }

                b'e' | b'E' if !has_exponent && !is_complex => {
                    is_float = true;
                    has_exponent = true;
                    buf.push(c as char);
                    self.next();

                    // Optional exponent sign
                    if let Some(sign @ (b'+' | b'-')) = self.peek() {
                        buf.push(sign as char);
                        self.next();
                    }
                }

                b'i' if !is_complex => {
                    is_complex = true;
                    self.next();
                }

                // Underscores are skipped in numbers
                b'_' => {
                    self.next();
                }

                b'a'..=b'z' | b'A'..=b'Z' => {
                    is_valid = false;
                    buf.push(c as char);
                    self.next();
                }

                _ => break,
            }
        }

        if !is_valid {
            self.diagnostics.error(Diagnostic::InvalidNum {
                lexeme: buf.clone(),
                span: Span { line, col },
            });
            
            TokenKind::ErrorToken
        } else if is_complex {
            match buf.parse::<f32>() {
                Ok(n) => TokenKind::ComplexLiteral(0.0, n),
                Err(_) => {
                    self.diagnostics.error(Diagnostic::InvalidNum {
                        lexeme: buf.clone(),
                        span: Span { line, col },
                    });
                    
                    TokenKind::ErrorToken
                }
            }
        } else if is_float {
            match buf.parse::<f64>() {
                Ok(n) => TokenKind::FloatLiteral(n),
                Err(_) => {
                    self.diagnostics.error(Diagnostic::InvalidNum {
                        lexeme: buf.clone(),
                        span: Span { line, col },
                    });
                    
                    TokenKind::ErrorToken
                }
            }
        } else {
            match buf.parse::<i64>() {
                Ok(n) => TokenKind::IntLiteral(n),
                Err(_) => {
                    self.diagnostics.error(Diagnostic::InvalidNum {
                        lexeme: buf.clone(),
                        span: Span { line, col },
                    });
                    
                    TokenKind::ErrorToken
                }
            }
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::compiler::lexer::token::TokenKind::*;

    fn kinds(tokens: &[Token]) -> Vec<TokenKind> {
        tokens.iter().map(|t| t.kind.clone()).collect()
    }

    #[test]
    fn test_comments() {
        let mut diagnostics = Diagnostics::new();
        let tokens = Lexer::new("+// asdklf;jsk \n =  ", &mut diagnostics).tokenize();

        assert_eq!(kinds(&tokens), vec![Plus, Equals, Eof]);

        let mut diagnostics = Diagnostics::new();
        let tokens = Lexer::new("  + /* jalsdjf\n asjflds*/ =", &mut diagnostics).tokenize();

        assert_eq!(kinds(&tokens), vec![Plus, Equals, Eof]);
    }

    #[test]
    fn test_unknown() {
        let mut diagnostics = Diagnostics::new();
        let tokens = Lexer::new("$", &mut diagnostics).tokenize();

        assert_eq!(kinds(&tokens), vec![ErrorToken, Eof]);
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn test_num() {
        let mut diagnostics = Diagnostics::new();
        let tokens = Lexer::new(
            "94f 9.9.9 10_000_000_000_000_000_000 99 9.8 1_000 24.4i i",
            &mut diagnostics,
        )
        .tokenize();

        assert_eq!(
            kinds(&tokens),
            vec![
                ErrorToken,
                ErrorToken,
                ErrorToken,
                IntLiteral(99),
                FloatLiteral(9.8),
                IntLiteral(1000),
                ComplexLiteral(0.0, 24.4),
                ComplexLiteral(0.0, 1.0),
                Eof
            ]
        );
        assert_eq!(diagnostics.num_errors(), 3);
    }

    #[test]
    fn test_scientific_notation() {
        let mut diagnostics = Diagnostics::new();
        let tokens = Lexer::new(
            "10e3 5e-1 1e4 1.0e6",
            &mut diagnostics,
        )
        .tokenize();

        assert_eq!(
            kinds(&tokens),
            vec![
                FloatLiteral(10000.0),
                FloatLiteral(0.5),
                FloatLiteral(10000.0),
                FloatLiteral(1000000.0),
                Eof
            ]
        );
        assert_eq!(diagnostics.num_errors(), 0);
    }

    #[test]
    fn test_identifiers() {
        let mut diagnostics = Diagnostics::new();
        let tokens = Lexer::new("id ai_ _ai 9ai", &mut diagnostics).tokenize();

        assert_eq!(
            kinds(&tokens),
            vec![
                Ident("id".to_string()),
                Ident("ai_".to_string()),
                Ident("_ai".to_string()),
                ErrorToken,
                Eof
            ]
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn test_every_token() {
        let mut diagnostics = Diagnostics::new();
        let tokens = Lexer::new(
            "
            ent_t rel_t net cases sample
            input output entity init let for in
            Bool Impulse Int Float Mod
            apple true 10 1.0
            uniform normal
            : ; , .
            ( ) { } [ ]
            > < >= <=
            == !=
            + - * / ^ %
            ~ exp ln floor abs
            | _
            = -> :=
            @
            $
            ",
            &mut diagnostics,
        )
        .tokenize();

        assert_eq!(
            kinds(&tokens),
            vec![
                Ent_t,
                Rel_t,
                NetToken,
                Cases,
                Sample,
                Input,
                Output,
                Ent,
                Init,
                Let,
                For,
                In,
                Bool,
                Impulse,
                Int,
                Float,
                Mod,
                Ident("apple".to_string()),
                BoolLiteral(true),
                IntLiteral(10),
                FloatLiteral(1.0),
                Uniform,
                Normal,
                Colon,
                Semicolon,
                Comma,
                Period,
                LParen,
                RParen,
                LBrace,
                RBrace,
                LSquare,
                RSquare,
                Gt,
                Lt,
                Ge,
                Le,
                Eq,
                Ne,
                Plus,
                Minus,
                Asterisk,
                Slash,
                Caret,
                Mod,
                BitNot,
                Exp,
                Ln,
                Floor,
                Abs,
                Pipe,
                Underscore,
                Equals,
                Arrow,
                Connect,
                At,
                ErrorToken,
                Eof,
            ]
        );
        assert_eq!(diagnostics.num_errors(), 1);
    }

    #[test]
    fn test_line_col() {
        let mut diagnostics = Diagnostics::new();
        let tokens = Lexer::new(" a\nbc\td_ 67\n  / /* \n*/ ;", &mut diagnostics).tokenize();

        assert_eq!(tokens[0].span.line, 1);
        assert_eq!(tokens[0].span.col, 2);

        assert_eq!(tokens[1].span.line, 2);
        assert_eq!(tokens[1].span.col, 1);

        assert_eq!(tokens[2].span.line, 2);
        assert_eq!(tokens[2].span.col, 7);

        assert_eq!(tokens[3].span.line, 2);
        assert_eq!(tokens[3].span.col, 10);

        assert_eq!(tokens[4].span.line, 3);
        assert_eq!(tokens[4].span.col, 3);

        assert_eq!(tokens[5].span.line, 4);
        assert_eq!(tokens[5].span.col, 4);
    }
}
