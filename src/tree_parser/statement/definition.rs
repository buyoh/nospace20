//! スコープを作る・名前空間に登録する定義（`func:` / `struct:` / `namespace:` / `import:`）の解析

use crate::base::SourceLocation;
use crate::token_parser::{Keyword, Token, TokenInfo};

use super::super::expression::TypeSpec;
use super::super::type_spec::parse_type_spec;
use super::{
    AliasParam, AliasParamKind, LocatedStatement, Statement, StatementBuilder, StructFieldDecl,
};

impl<'c, 'b: 'a, 'a> StatementBuilder<'c, 'b, 'a> {
    pub(super) fn parse_to_statements_func(&mut self, start_pos: usize) -> LocatedStatement {
        // 呼び出し元が既に Token::Keyword(Keyword::Func) を確認済み
        // Keyword トークンがコロンを内包済みのため、コロン消費は不要
        self.cur.iter.next();
        let id = match match_expect_token!(self.cur, self.cur.iter.next(), Token::Identifier(id) => id)
        {
            Ok(x) => x,
            Err(e) => {
                return LocatedStatement {
                    statement: Statement::Invalid(e),
                    location: SourceLocation::from_single(start_pos),
                };
            }
        };
        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::ParenthesisL);
        let mut args = Vec::<(String, Option<TypeSpec>)>::new();
        enum State {
            L,
            Var,
            Comma,
        }
        let mut state = State::L;
        loop {
            match self.cur.iter.peek() {
                Some((Token::Identifier(_), _)) => {
                    let (Token::Identifier(name), token_info) = self.cur.iter.next().unwrap()
                    else {
                        unreachable!();
                    };
                    if let State::Var = state {
                        self.cur.add_parse_error(token_info, "expected ','");
                    }
                    let mut type_annot = None;
                    if let Some((Token::At, _)) = self.cur.iter.peek() {
                        self.cur.iter.next();
                        match parse_type_spec(self.cur) {
                            Ok(spec) => type_annot = Some(spec),
                            Err(e) => {
                                return LocatedStatement {
                                    statement: Statement::Invalid(e),
                                    location: SourceLocation::from_single(start_pos),
                                };
                            }
                        }
                    }
                    args.push((name.clone(), type_annot));
                    state = State::Var;
                }
                Some((Token::Comma, token_info)) => {
                    self.cur.iter.next();
                    if let State::Var = state {
                        state = State::Comma;
                    } else {
                        self.cur.add_parse_error(token_info, "unexpected ','");
                    }
                }
                Some((Token::ParenthesisR, token_info)) => {
                    self.cur.iter.next();
                    // Quality-5: trailing comma `f(x,)` のエラーメッセージを改善
                    // State::Comma の場合は最後のカンマの位置でエラーを出すべきだが、
                    // 現状ではカンマを消費した時点で State::Comma に遷移し ')' の位置でエラーとなる。
                    // ここでは `)` の位置で "trailing ','" として報告する。
                    if let State::Comma = state {
                        self.cur.add_parse_error(token_info, "trailing ','");
                    } else {
                        break;
                    }
                }
                Some((token, token_info)) => {
                    self.cur.iter.next();
                    self.cur.add_parse_error(
                        token_info,
                        format!("unexpected token {}", token.describe()),
                    );
                    break;
                }
                None => {
                    self.cur.add_end_error("unexpected end of input");
                    break;
                }
            }
        }

        let mut return_type = None;
        if let Some((Token::At, _)) = self.cur.iter.peek() {
            self.cur.iter.next();
            match parse_type_spec(self.cur) {
                Ok(spec) => return_type = Some(spec),
                Err(e) => {
                    return LocatedStatement {
                        statement: Statement::Invalid(e),
                        location: SourceLocation::from_single(start_pos),
                    };
                }
            }
        }

        // ')' の後に ',' alias: ... が続く場合はテンプレート関数
        if matches!(self.cur.iter.peek(), Some((Token::Comma, _))) {
            // 次が alias: キーワードかどうか先読みして確認できないため、
            // parse_alias_params に委譲する。alias: が続かない場合は空リストを返す。
            let alias_params = self.parse_alias_params(start_pos);
            if !alias_params.is_empty() {
                // テンプレート関数: `{` を期待
                if let Err(e) = match_expect_token!(self.cur, self.cur.iter.peek(), Token::BraceL) {
                    self.cur.iter.next();
                    return LocatedStatement {
                        statement: Statement::Invalid(e),
                        location: SourceLocation::from_single(start_pos),
                    };
                }
                let body = self.parse_to_statements_block();
                let end_pos = self.cur.current_pos();
                return LocatedStatement {
                    statement: Statement::TemplateFunctionDefinition {
                        name: id.clone(),
                        args,
                        alias_params,
                        body,
                        return_type,
                    },
                    location: SourceLocation::new(start_pos, end_pos),
                };
            }
        }

        if let Err(e) = match_expect_token!(self.cur, self.cur.iter.peek(), Token::BraceL) {
            self.cur.iter.next(); // NOTE: nextが安全だが不親切とは思う
            return LocatedStatement {
                statement: Statement::Invalid(e),
                location: SourceLocation::from_single(start_pos),
            };
        }
        let body = self.parse_to_statements_block();
        let end_pos = self.cur.current_pos();
        LocatedStatement {
            statement: Statement::FunctionDeclaration(id.clone(), args, body, return_type),
            location: SourceLocation::new(start_pos, end_pos),
        }
    }

    /// `func:` キーワードに続くエイリアスパラメータリストをパースする。
    ///
    /// 呼び出し元で `func: name(args)` まで消費済み。`)` の直後から読み込む。
    /// `,` が続く限り `alias: kind: name(params)` 形式を繰り返しパースする。
    fn parse_alias_params(&mut self, start_pos: usize) -> Vec<AliasParam> {
        let mut params = Vec::new();
        // ',' alias: kind: name ... という連続パターン
        while matches!(self.cur.iter.peek(), Some((Token::Comma, _))) {
            self.cur.iter.next(); // ',' を消費

            // 次が alias: キーワードでなければ終了（通常関数の場合の安全策）
            if !matches!(
                self.cur.iter.peek(),
                Some((Token::Keyword(Keyword::Alias), _))
            ) {
                // comma を戻すことができないので、エラーとして終了
                break;
            }
            self.cur.iter.next(); // 'alias:' キーワードを消費

            // 'func:', 'constexpr:', 'static:' のいずれかを期待
            match self.cur.iter.next() {
                Some((Token::Keyword(Keyword::Func), _)) => {
                    // alias: func: name(arg1, arg2, ...)
                    let param_name = match match_expect_token!(self.cur, self.cur.iter.next(), Token::Identifier(id) => id)
                    {
                        Ok(x) => x,
                        Err(_) => break,
                    };
                    // 引数リストをパース
                    match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::ParenthesisL);
                    let mut func_args = Vec::new();
                    loop {
                        match self.cur.iter.peek() {
                            Some((Token::ParenthesisR, _)) => {
                                self.cur.iter.next();
                                break;
                            }
                            Some((Token::Identifier(_), _)) => {
                                if let Some((Token::Identifier(arg_name), _)) = self.cur.iter.next()
                                {
                                    func_args.push(arg_name.clone());
                                }
                                if let Some((Token::Comma, _)) = self.cur.iter.peek() {
                                    self.cur.iter.next();
                                }
                            }
                            _ => {
                                self.cur.iter.next();
                                break;
                            }
                        }
                    }
                    params.push(AliasParam {
                        name: param_name.to_string(),
                        kind: AliasParamKind::Func(func_args),
                    });
                }
                Some((Token::Keyword(Keyword::Constexpr), _)) => {
                    // alias: constexpr: name
                    let param_name = match match_expect_token!(self.cur, self.cur.iter.next(), Token::Identifier(id) => id)
                    {
                        Ok(x) => x,
                        Err(_) => break,
                    };
                    params.push(AliasParam {
                        name: param_name.to_string(),
                        kind: AliasParamKind::Constexpr,
                    });
                }
                Some((Token::Keyword(Keyword::Static), _)) => {
                    // alias: static: name
                    let param_name = match match_expect_token!(self.cur, self.cur.iter.next(), Token::Identifier(id) => id)
                    {
                        Ok(x) => x,
                        Err(_) => break,
                    };
                    params.push(AliasParam {
                        name: param_name.to_string(),
                        kind: AliasParamKind::Static,
                    });
                }
                Some((_, token_info)) => {
                    self.cur.add_parse_error(
                        token_info,
                        "expected 'func:', 'constexpr:', or 'static:' after 'alias:' in template parameter",
                    );
                    break;
                }
                None => {
                    self.cur
                        .add_end_error("unexpected end of input in template alias parameter");
                    break;
                }
            }
        }
        let _ = start_pos;
        params
    }

    pub(super) fn parse_to_statements_struct(&mut self, start_pos: usize) -> LocatedStatement {
        self.cur.iter.next();
        let name = match match_expect_token!(self.cur, self.cur.iter.next(), Token::Identifier(id) => id)
        {
            Ok(x) => x,
            Err(e) => {
                return LocatedStatement {
                    statement: Statement::Invalid(e),
                    location: SourceLocation::from_single(start_pos),
                }
            }
        };

        if !name
            .chars()
            .next()
            .map(|c| c.is_ascii_uppercase())
            .unwrap_or(false)
        {
            let err_idx = self.cur.add_parse_error(
                &TokenInfo {
                    code_pointer: start_pos,
                },
                "struct name must start with an uppercase letter",
            );
            return LocatedStatement {
                statement: Statement::Invalid(err_idx),
                location: SourceLocation::from_single(start_pos),
            };
        }

        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::ParenthesisL);
        let mut fields = Vec::new();

        loop {
            match self.cur.iter.peek() {
                Some((Token::ParenthesisR, _)) => {
                    self.cur.iter.next();
                    break;
                }
                Some((Token::Comma, token_info)) => {
                    self.cur.add_parse_error(token_info, "unexpected comma");
                    self.cur.iter.next();
                }
                Some(_) => match self.parse_struct_field(start_pos) {
                    Ok(field) => {
                        fields.push(field);
                        if let Some((Token::Comma, _)) = self.cur.iter.peek() {
                            self.cur.iter.next();
                        }
                    }
                    Err(e) => {
                        return LocatedStatement {
                            statement: Statement::Invalid(e),
                            location: SourceLocation::from_single(start_pos),
                        };
                    }
                },
                None => {
                    let err_idx = self
                        .cur
                        .add_end_error("unexpected end of input in struct declaration");
                    return LocatedStatement {
                        statement: Statement::Invalid(err_idx),
                        location: SourceLocation::from_single(start_pos),
                    };
                }
            }
        }

        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::Semicolon);
        let end_pos = self.cur.current_pos();
        LocatedStatement {
            statement: Statement::StructDeclaration(name.to_string(), fields),
            location: SourceLocation::new(start_pos, end_pos),
        }
    }

    fn parse_struct_field(&mut self, _start_pos: usize) -> Result<StructFieldDecl, usize> {
        let name = match match_expect_token!(self.cur, self.cur.iter.next(), Token::Identifier(id) => id)
        {
            Ok(x) => x,
            Err(e) => return Err(e),
        };

        if let Some((Token::At, _)) = self.cur.iter.peek() {
            self.cur.iter.next();
            let type_spec = parse_type_spec(self.cur)?;
            return Ok(StructFieldDecl {
                name: name.to_string(),
                type_spec: Some(type_spec),
                array_size: None,
            });
        }

        if let Some((Token::BracketL, _)) = self.cur.iter.peek() {
            self.cur.iter.next();
            let size = match self.cur.iter.next() {
                Some((Token::Number(n), token_info)) if *n > 0 => {
                    // バグ: `*n as usize` は usize が 32bit の環境（wasm32）で上位ビットを切り捨て、
                    // 宣言と異なる配列サイズになっていた。
                    // 解決策: usize::try_from で変換し、収まらない場合は parse error にする。
                    match usize::try_from(*n) {
                        Ok(size) => size,
                        Err(_) => {
                            let e = self.cur.add_parse_error(token_info, "array size too large");
                            return Err(e);
                        }
                    }
                }
                Some((_, token_info)) => {
                    let e = self.cur.add_parse_error(token_info, "expected array size");
                    return Err(e);
                }
                None => {
                    let e = self.cur.add_end_error("unexpected end of input");
                    return Err(e);
                }
            };
            match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::BracketR);
            return Ok(StructFieldDecl {
                name: name.to_string(),
                type_spec: None,
                array_size: Some(size),
            });
        }

        Ok(StructFieldDecl {
            name: name.to_string(),
            type_spec: None,
            array_size: None,
        })
    }

    pub(super) fn parse_to_statements_namespace(&mut self, start_pos: usize) -> LocatedStatement {
        // 呼び出し元が既に Token::Keyword(Keyword::Namespace) を確認済み
        // Keyword トークンがコロンを内包済みのため、コロン消費は不要
        self.cur.iter.next();
        let name = match match_expect_token!(self.cur, self.cur.iter.next(), Token::Identifier(id) => id)
        {
            Ok(x) => x,
            Err(e) => {
                return LocatedStatement {
                    statement: Statement::Invalid(e),
                    location: SourceLocation::from_single(start_pos),
                };
            }
        };
        let body = self.parse_to_statements_block();
        let end_pos = self.cur.current_pos();
        LocatedStatement {
            statement: Statement::NamespaceDeclaration(name.to_string(), body),
            location: SourceLocation::new(start_pos, end_pos),
        }
    }

    pub(super) fn parse_to_statements_import(&mut self, start_pos: usize) -> LocatedStatement {
        self.cur.iter.next();

        let mut is_weak = false;
        let mut is_export = false;

        loop {
            match self.cur.iter.peek() {
                Some((Token::Keyword(Keyword::Weak), _)) => {
                    if is_weak {
                        let pos = self.cur.current_pos();
                        let err_idx = self.cur.add_parse_error(
                            &TokenInfo { code_pointer: pos },
                            "duplicate 'weak:' modifier",
                        );
                        self.cur.skip_to_semicolon();
                        return LocatedStatement {
                            statement: Statement::Invalid(err_idx),
                            location: SourceLocation::from_single(start_pos),
                        };
                    }
                    is_weak = true;
                    self.cur.iter.next();
                }
                Some((Token::Keyword(Keyword::Export), _)) => {
                    if is_export {
                        let pos = self.cur.current_pos();
                        let err_idx = self.cur.add_parse_error(
                            &TokenInfo { code_pointer: pos },
                            "duplicate 'export:' modifier",
                        );
                        self.cur.skip_to_semicolon();
                        return LocatedStatement {
                            statement: Statement::Invalid(err_idx),
                            location: SourceLocation::from_single(start_pos),
                        };
                    }
                    is_export = true;
                    self.cur.iter.next();
                }
                _ => break,
            }
        }

        let namespace_name = match match_expect_token!(self.cur, self.cur.iter.next(), Token::Identifier(id) => id)
        {
            Ok(x) => x,
            Err(e) => {
                self.cur.skip_to_semicolon();
                return LocatedStatement {
                    statement: Statement::Invalid(e),
                    location: SourceLocation::from_single(start_pos),
                };
            }
        };

        match_expect_token_unused!(self.cur, self.cur.iter.next(), Token::Semicolon);
        let end_pos = self.cur.current_pos();

        LocatedStatement {
            statement: Statement::ImportDeclaration {
                namespace_name: namespace_name.to_string(),
                is_weak,
                is_export,
            },
            location: SourceLocation::new(start_pos, end_pos),
        }
    }
}
