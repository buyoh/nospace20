//! Semantic Analyzer のテストコード

use super::*;
use crate::base::SourceLocation;
use crate::tree_parser::LocatedExpression;

/// Expression を LocatedExpression に包むヘルパー関数（テスト位置情報はダミー）
fn loc_expr(expression: Expression) -> Box<LocatedExpression> {
    Box::new(LocatedExpression {
        expression,
        location: SourceLocation::new(0, 0),
    })
}

#[test]
fn test_error_return_outside_function() {
    // return:0; at root level should error with position
    let statements = vec![LocatedStatement {
        statement: Statement::Return(Some(loc_expr(Expression::Factor(0)))),
        location: SourceLocation::new(10, 20),
    }];

    let result = analyze(&statements);
    assert!(result.is_err());

    let errors = match result {
        Err(e) => e,
        Ok(_) => panic!("Expected error"),
    };
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code_pointer, Some(10));
    assert!(errors[0]
        .message
        .contains("return statement outside of function"));
}

#[test]
fn test_error_break_outside_function() {
    let statements = vec![LocatedStatement {
        statement: Statement::Break,
        location: SourceLocation::new(25, 30),
    }];

    let result = analyze(&statements);
    assert!(result.is_err());

    let errors = match result {
        Err(e) => e,
        Ok(_) => panic!("Expected error"),
    };
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code_pointer, Some(25));
    assert!(errors[0]
        .message
        .contains("break statement outside of function"));
}

#[test]
fn test_error_continue_outside_function() {
    let statements = vec![LocatedStatement {
        statement: Statement::Continue,
        location: SourceLocation::new(35, 45),
    }];

    let result = analyze(&statements);
    assert!(result.is_err());

    let errors = match result {
        Err(e) => e,
        Ok(_) => panic!("Expected error"),
    };
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code_pointer, Some(35));
    assert!(errors[0]
        .message
        .contains("continue statement outside of function"));
}

#[test]
fn test_success_expression_at_root_level() {
    // グローバル変数の初期化式を許可
    let statements = vec![LocatedStatement {
        statement: Statement::Expression(loc_expr(Expression::Factor(42))),
        location: SourceLocation::new(50, 55),
    }];

    let result = analyze(&statements);
    assert!(result.is_ok());
}

#[test]
fn test_success_block_scoped_variable() {
    let var_decl = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "x".to_string(),
            loc_expr(Expression::Factor(0)),
            false, // non-static
            false,
            None, // not an array
            None,
        ),
        location: SourceLocation::new(150, 160),
    };

    // ブロックスコープでの変数宣言をシミュレート
    // If式のthen節内で変数宣言を試みる
    let if_expr = LocatedStatement {
        statement: Statement::Expression(loc_expr(Expression::If(
            loc_expr(Expression::Factor(1)),
            vec![var_decl], // block内の変数宣言
            vec![],
        ))),
        location: SourceLocation::new(140, 170),
    };

    let func = LocatedStatement {
        statement: Statement::FunctionDeclaration("test".to_string(), vec![], vec![if_expr], None),
        location: SourceLocation::new(135, 175),
    };

    let statements = vec![func];
    let result = analyze(&statements);
    assert!(result.is_ok());
}

#[test]
fn test_success_global_variable() {
    // グローバル変数を許可
    let var_decl = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "global".to_string(),
            loc_expr(Expression::Factor(42)),
            false, // non-static explicitly, but global is implicitly static
            false,
            None, // not an array
            None,
        ),
        location: SourceLocation::new(200, 210),
    };

    let statements = vec![var_decl];
    let result = analyze(&statements);
    assert!(result.is_ok());

    let scope = result.unwrap();
    // グローバル変数が登録されていることを確認
    assert_eq!(scope.root_scope.variable_count, 1);
    assert!(scope.root_scope.variables[0].is_static); // 暗黙的に static
}

#[test]
fn test_success_simple_function() {
    // func: main() { return:0; }
    let return_stmt = LocatedStatement {
        statement: Statement::Return(Some(loc_expr(Expression::Factor(0)))),
        location: SourceLocation::new(20, 30),
    };

    let func = LocatedStatement {
        statement: Statement::FunctionDeclaration(
            "__main".to_string(),
            vec![],
            vec![return_stmt],
            None,
        ),
        location: SourceLocation::new(0, 35),
    };

    let statements = vec![func];
    let result = analyze(&statements);
    assert!(result.is_ok());
}

#[test]
fn test_success_ref_variable() {
    // func: main() { let: x; &x; return:0; }
    let var_decl = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "x".to_string(),
            loc_expr(Expression::Factor(0)),
            false,
            false,
            None,
            None,
        ),
        location: SourceLocation::new(20, 30),
    };

    let ref_expr = LocatedStatement {
        statement: Statement::Expression(loc_expr(Expression::Operation1(
            Operator1::Ref,
            loc_expr(Expression::Variable("x".to_string())),
        ))),
        location: SourceLocation::new(35, 40),
    };

    let return_stmt = LocatedStatement {
        statement: Statement::Return(Some(loc_expr(Expression::Factor(0)))),
        location: SourceLocation::new(45, 55),
    };

    let func = LocatedStatement {
        statement: Statement::FunctionDeclaration(
            "__main".to_string(),
            vec![],
            vec![var_decl, ref_expr, return_stmt],
            None,
        ),
        location: SourceLocation::new(0, 60),
    };

    let statements = vec![func];
    let result = analyze(&statements);
    assert!(result.is_ok());
}

#[test]
fn test_error_ref_literal() {
    // func: main() { &5; return:0; }
    let ref_expr = LocatedStatement {
        statement: Statement::Expression(loc_expr(Expression::Operation1(
            Operator1::Ref,
            loc_expr(Expression::Factor(5)),
        ))),
        location: SourceLocation::new(20, 25),
    };

    let return_stmt = LocatedStatement {
        statement: Statement::Return(Some(loc_expr(Expression::Factor(0)))),
        location: SourceLocation::new(30, 40),
    };

    let func = LocatedStatement {
        statement: Statement::FunctionDeclaration(
            "__main".to_string(),
            vec![],
            vec![ref_expr, return_stmt],
            None,
        ),
        location: SourceLocation::new(0, 45),
    };

    let statements = vec![func];
    let result = analyze(&statements);
    assert!(result.is_err());

    let errors = match result {
        Err(e) => e,
        Ok(_) => panic!("Expected error"),
    };
    assert_eq!(errors.len(), 1);
    assert!(errors[0]
        .message
        .contains("reference operator (&) can only be applied to variables"));
}

#[test]
fn test_error_ref_expression() {
    // func: main() { let: x; &(x + 1); return:0; }
    let var_decl = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "x".to_string(),
            loc_expr(Expression::Factor(0)),
            false,
            false,
            None,
            None,
        ),
        location: SourceLocation::new(20, 30),
    };

    let ref_expr = LocatedStatement {
        statement: Statement::Expression(loc_expr(Expression::Operation1(
            Operator1::Ref,
            loc_expr(Expression::Operation2(
                Operator2::Plus,
                loc_expr(Expression::Variable("x".to_string())),
                loc_expr(Expression::Factor(1)),
            )),
        ))),
        location: SourceLocation::new(35, 45),
    };

    let return_stmt = LocatedStatement {
        statement: Statement::Return(Some(loc_expr(Expression::Factor(0)))),
        location: SourceLocation::new(50, 60),
    };

    let func = LocatedStatement {
        statement: Statement::FunctionDeclaration(
            "__main".to_string(),
            vec![],
            vec![var_decl, ref_expr, return_stmt],
            None,
        ),
        location: SourceLocation::new(0, 65),
    };

    let statements = vec![func];
    let result = analyze(&statements);
    assert!(result.is_err());

    let errors = match result {
        Err(e) => e,
        Ok(_) => panic!("Expected error"),
    };
    assert_eq!(errors.len(), 1);
    assert!(errors[0]
        .message
        .contains("reference operator (&) can only be applied to variables"));
}

#[test]
fn test_success_deref_variable() {
    // func: main() { let: p; *p; return:0; }
    let var_decl = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "p".to_string(),
            loc_expr(Expression::Factor(0)),
            false,
            false,
            None,
            None,
        ),
        location: SourceLocation::new(20, 30),
    };

    let deref_expr = LocatedStatement {
        statement: Statement::Expression(loc_expr(Expression::Operation1(
            Operator1::Deref,
            loc_expr(Expression::Variable("p".to_string())),
        ))),
        location: SourceLocation::new(35, 40),
    };

    let return_stmt = LocatedStatement {
        statement: Statement::Return(Some(loc_expr(Expression::Factor(0)))),
        location: SourceLocation::new(45, 55),
    };

    let func = LocatedStatement {
        statement: Statement::FunctionDeclaration(
            "__main".to_string(),
            vec![],
            vec![var_decl, deref_expr, return_stmt],
            None,
        ),
        location: SourceLocation::new(0, 60),
    };

    let statements = vec![func];
    let result = analyze(&statements);
    assert!(result.is_ok());
}

// === Array Tests ===

#[test]
fn test_success_array_declaration() {
    // func: main() { let: arr[3]; return:0; }
    let var_decl = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "arr".to_string(),
            loc_expr(Expression::Factor(0)),
            false,
            false,
            Some(3), // array size
            None,
        ),
        location: SourceLocation::new(20, 30),
    };

    let return_stmt = LocatedStatement {
        statement: Statement::Return(Some(loc_expr(Expression::Factor(0)))),
        location: SourceLocation::new(35, 45),
    };

    let func = LocatedStatement {
        statement: Statement::FunctionDeclaration(
            "__main".to_string(),
            vec![],
            vec![var_decl, return_stmt],
            None,
        ),
        location: SourceLocation::new(0, 50),
    };

    let statements = vec![func];
    let result = analyze(&statements);
    assert!(result.is_ok());

    let scope = result.unwrap();
    let func = scope.get_function("__main").unwrap();
    assert_eq!(func.block.scope.variable_count, 3); // 配列は3スロット占有
    assert_eq!(func.block.scope.variables.len(), 1); // 変数自体は1つ
    assert_eq!(func.block.scope.variables[0].array_size, Some(3));
}

#[test]
fn test_success_multiple_variables_with_array() {
    // func: main() { let: a; let: arr[3]; let: b; return:0; }
    let var_a = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "a".to_string(),
            loc_expr(Expression::Factor(0)),
            false,
            false,
            None,
            None,
        ),
        location: SourceLocation::new(20, 25),
    };

    let var_arr = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "arr".to_string(),
            loc_expr(Expression::Factor(0)),
            false,
            false,
            Some(3),
            None,
        ),
        location: SourceLocation::new(30, 40),
    };

    let var_b = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "b".to_string(),
            loc_expr(Expression::Factor(0)),
            false,
            false,
            None,
            None,
        ),
        location: SourceLocation::new(45, 50),
    };

    let return_stmt = LocatedStatement {
        statement: Statement::Return(Some(loc_expr(Expression::Factor(0)))),
        location: SourceLocation::new(55, 65),
    };

    let func = LocatedStatement {
        statement: Statement::FunctionDeclaration(
            "__main".to_string(),
            vec![],
            vec![var_a, var_arr, var_b, return_stmt],
            None,
        ),
        location: SourceLocation::new(0, 70),
    };

    let statements = vec![func];
    let result = analyze(&statements);
    assert!(result.is_ok());

    let scope = result.unwrap();
    let func = scope.get_function("__main").unwrap();
    assert_eq!(func.block.scope.variable_count, 5); // a(1) + arr(3) + b(1) = 5
    assert_eq!(*func.block.scope.variable_indices.get("a").unwrap(), 0);
    assert_eq!(*func.block.scope.variable_indices.get("arr").unwrap(), 1);
    assert_eq!(*func.block.scope.variable_indices.get("b").unwrap(), 4);
}

#[test]
fn test_success_array_access() {
    // func: main() { let: arr[3]; arr[0]; return:0; }
    let var_decl = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "arr".to_string(),
            loc_expr(Expression::Factor(0)),
            false,
            false,
            Some(3),
            None,
        ),
        location: SourceLocation::new(20, 30),
    };

    let array_access = LocatedStatement {
        statement: Statement::Expression(loc_expr(Expression::ArrayAccess(
            "arr".to_string(),
            loc_expr(Expression::Factor(0)),
        ))),
        location: SourceLocation::new(35, 45),
    };

    let return_stmt = LocatedStatement {
        statement: Statement::Return(Some(loc_expr(Expression::Factor(0)))),
        location: SourceLocation::new(50, 60),
    };

    let func = LocatedStatement {
        statement: Statement::FunctionDeclaration(
            "__main".to_string(),
            vec![],
            vec![var_decl, array_access, return_stmt],
            None,
        ),
        location: SourceLocation::new(0, 65),
    };

    let statements = vec![func];
    let result = analyze(&statements);
    assert!(result.is_ok());
}

#[test]
fn test_success_array_assignment() {
    // func: main() { let: arr[3]; arr[0] = 5; return:0; }
    let var_decl = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "arr".to_string(),
            loc_expr(Expression::Factor(0)),
            false,
            false,
            Some(3),
            None,
        ),
        location: SourceLocation::new(20, 30),
    };

    let array_assign = LocatedStatement {
        statement: Statement::Expression(loc_expr(Expression::Operation2(
            Operator2::Assign,
            loc_expr(Expression::ArrayAccess(
                "arr".to_string(),
                loc_expr(Expression::Factor(0)),
            )),
            loc_expr(Expression::Factor(5)),
        ))),
        location: SourceLocation::new(35, 50),
    };

    let return_stmt = LocatedStatement {
        statement: Statement::Return(Some(loc_expr(Expression::Factor(0)))),
        location: SourceLocation::new(55, 65),
    };

    let func = LocatedStatement {
        statement: Statement::FunctionDeclaration(
            "__main".to_string(),
            vec![],
            vec![var_decl, array_assign, return_stmt],
            None,
        ),
        location: SourceLocation::new(0, 70),
    };

    let statements = vec![func];
    let result = analyze(&statements);
    assert!(result.is_ok());
}

#[test]
fn test_error_array_access_non_array() {
    // arr[i] は *(&arr + i) と同義。非配列変数へのアクセスも許可される。
    // func: main() { let: x; x[0]; return:0; }
    let var_decl = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "x".to_string(),
            loc_expr(Expression::Factor(0)),
            false,
            false,
            None, // not an array
            None,
        ),
        location: SourceLocation::new(20, 30),
    };

    let array_access = LocatedStatement {
        statement: Statement::Expression(loc_expr(Expression::ArrayAccess(
            "x".to_string(),
            loc_expr(Expression::Factor(0)),
        ))),
        location: SourceLocation::new(35, 45),
    };

    let return_stmt = LocatedStatement {
        statement: Statement::Return(Some(loc_expr(Expression::Factor(0)))),
        location: SourceLocation::new(50, 60),
    };

    let func = LocatedStatement {
        statement: Statement::FunctionDeclaration(
            "__main".to_string(),
            vec![],
            vec![var_decl, array_access, return_stmt],
            None,
        ),
        location: SourceLocation::new(0, 65),
    };

    let statements = vec![func];
    let result = analyze(&statements);
    // 非配列変数へのインデックスアクセスは合法
    assert!(result.is_ok());
}

#[test]
fn test_error_array_access_undefined() {
    // func: main() { undeclared[0]; return:0; }
    let array_access = LocatedStatement {
        statement: Statement::Expression(loc_expr(Expression::ArrayAccess(
            "undeclared".to_string(),
            loc_expr(Expression::Factor(0)),
        ))),
        location: SourceLocation::new(20, 35),
    };

    let return_stmt = LocatedStatement {
        statement: Statement::Return(Some(loc_expr(Expression::Factor(0)))),
        location: SourceLocation::new(40, 50),
    };

    let func = LocatedStatement {
        statement: Statement::FunctionDeclaration(
            "__main".to_string(),
            vec![],
            vec![array_access, return_stmt],
            None,
        ),
        location: SourceLocation::new(0, 55),
    };

    let statements = vec![func];
    let result = analyze(&statements);
    assert!(result.is_err());

    let errors = match result {
        Err(e) => e,
        Ok(_) => panic!("Expected error"),
    };
    assert!(errors[0].message.contains("undefined variable"));
}

#[test]
fn test_success_ref_array_element() {
    // func: main() { let: arr[3]; &arr[0]; return:0; }
    let var_decl = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "arr".to_string(),
            loc_expr(Expression::Factor(0)),
            false,
            false,
            Some(3),
            None,
        ),
        location: SourceLocation::new(20, 30),
    };

    let ref_expr = LocatedStatement {
        statement: Statement::Expression(loc_expr(Expression::Operation1(
            Operator1::Ref,
            loc_expr(Expression::ArrayAccess(
                "arr".to_string(),
                loc_expr(Expression::Factor(0)),
            )),
        ))),
        location: SourceLocation::new(35, 45),
    };

    let return_stmt = LocatedStatement {
        statement: Statement::Return(Some(loc_expr(Expression::Factor(0)))),
        location: SourceLocation::new(50, 60),
    };

    let func = LocatedStatement {
        statement: Statement::FunctionDeclaration(
            "__main".to_string(),
            vec![],
            vec![var_decl, ref_expr, return_stmt],
            None,
        ),
        location: SourceLocation::new(0, 65),
    };

    let statements = vec![func];
    let result = analyze(&statements);
    assert!(result.is_ok());
}

#[test]
fn test_success_static_array() {
    // func: main() { static: arr[3]; return:0; }
    let var_decl = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "arr".to_string(),
            loc_expr(Expression::Factor(0)),
            true, // static
            false,
            Some(3),
            None,
        ),
        location: SourceLocation::new(20, 30),
    };

    let return_stmt = LocatedStatement {
        statement: Statement::Return(Some(loc_expr(Expression::Factor(0)))),
        location: SourceLocation::new(35, 45),
    };

    let func = LocatedStatement {
        statement: Statement::FunctionDeclaration(
            "__main".to_string(),
            vec![],
            vec![var_decl, return_stmt],
            None,
        ),
        location: SourceLocation::new(0, 50),
    };

    let statements = vec![func];
    let result = analyze(&statements);
    assert!(result.is_ok());

    let scope = result.unwrap();
    let func = scope.get_function("__main").unwrap();
    assert!(func.block.scope.variables[0].is_static);
    assert_eq!(func.block.scope.variables[0].array_size, Some(3));
}

#[test]
fn test_variable_slot_index() {
    // func: main() { let: a; let: arr[3]; let: b; return:0; }
    // slot_index: a=0, arr=1, b=4
    let var_a = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "a".to_string(),
            loc_expr(Expression::Factor(0)),
            false,
            false,
            None,
            None,
        ),
        location: SourceLocation::new(20, 30),
    };

    let var_arr = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "arr".to_string(),
            loc_expr(Expression::Factor(0)),
            false,
            false,
            Some(3),
            None,
        ),
        location: SourceLocation::new(40, 50),
    };

    let var_b = LocatedStatement {
        statement: Statement::VariableDeclaration(
            "b".to_string(),
            loc_expr(Expression::Factor(0)),
            false,
            false,
            None,
            None,
        ),
        location: SourceLocation::new(60, 70),
    };

    let ret = LocatedStatement {
        statement: Statement::Return(Some(loc_expr(Expression::Factor(0)))),
        location: SourceLocation::new(80, 90),
    };

    let func = LocatedStatement {
        statement: Statement::FunctionDeclaration(
            "__main".to_string(),
            vec![],
            vec![var_a, var_arr, var_b, ret],
            None,
        ),
        location: SourceLocation::new(0, 100),
    };

    let statements = vec![func];
    let result = analyze(&statements);
    assert!(result.is_ok());

    let scope = result.unwrap();
    let func = scope.get_function("__main").unwrap();

    // slot_index が正しく設定されていることを確認
    assert_eq!(func.block.scope.variables[0].slot_index, 0); // a
    assert_eq!(func.block.scope.variables[1].slot_index, 1); // arr
    assert_eq!(func.block.scope.variables[2].slot_index, 4); // b (arr が 3 スロット使用)
}

/// ソースコードを字句解析・構文解析して意味解析する（テスト用）
fn analyze_source(source: &str) -> Result<Program, Vec<CodeParseError>> {
    let tokens = crate::parse_to_tokens(&source.to_string()).expect("tokenize failed");
    let tree = crate::parse_to_tree(&tokens).expect("parse failed");
    analyze(&tree)
}

#[test]
fn test_block_nested_func_array_access_skips_enclosing_block_array() {
    // ブロック内の関数 g の a[1] は、ブロックの非 static 配列 a[3] ではなくグローバル配列 a[5] を指す。
    // 解決結果（IdentifierRef）と配列サイズが同じ変数のものであることを確認する
    let source = "
        let: a[5];
        func: f() {
          {
            let: a[3];
            func: g() { return: a[1]; }
            return: g();
          };
        }
        func: __main() { __puti(f()); }
    ";
    let scope = analyze_source(source).expect("analyze failed");
    let g = scope.get_function("g").expect("g must be registered");
    let return_expr = match &g.block.statements[..] {
        [LocatedExecStatement {
            statement: ExecStatement::Return(Some(expr)),
            ..
        }] => expr,
        _ => panic!("g must consist of a single return statement"),
    };
    match &return_expr.expression {
        ExecExpression::ArrayAccess(id_ref, _, array_size) => {
            assert!(id_ref.is_global, "a must resolve to the global array");
            assert_eq!(*array_size, 5);
        }
        _ => panic!("return expression must be an array access"),
    }
}

/// 解析のエラーメッセージを 1 つの文字列にまとめる（成功した場合は panic）
fn analyze_error_message(source: &str) -> String {
    match analyze_source(source) {
        Ok(_) => panic!("analysis must fail: {}", source),
        Err(errors) => errors
            .iter()
            .map(|e| e.message.clone())
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

#[test]
fn test_static_initializer_boundary_excludes_declaring_scope() {
    // 初期化子の境界は宣言したスコープの上にある。宣言したブロック自身の非 static 変数は境界の外
    let message = analyze_error_message("func: f() { { let: a(5); static: s(a); }; }");
    assert!(
        message.contains("cannot reference non-static variable 'a'"),
        "{}",
        message
    );
}

#[test]
fn test_static_initializer_allows_its_own_block_variables_and_statics() {
    // 初期化子の中のブロックの変数は境界の内側。static 変数・グローバル変数は境界の外でも参照できる
    let source = "
        let: g(1);
        func: f() {
          static: a(2);
          { static: b(a + g); static: c({ let: t(3); t + b; }); return: c; };
        }
        func: __main() { __puti(f()); }
    ";
    assert!(analyze_source(source).is_ok());
}

#[test]
fn test_static_initializer_does_not_fall_back_to_same_named_global() {
    // 外の非 static 変数を見つけた時点でエラーにする（外側の同名のグローバル変数に解決しない）
    let message =
        analyze_error_message("let: a(9); func: f() { let: a(1); static: s(a); return: s; }");
    assert!(
        message.contains("cannot reference non-static variable 'a'"),
        "{}",
        message
    );
}

#[test]
fn test_exec_context_new_unit_inside_static_initializer() {
    // 初期化子の中で定義した関数は新しい実行単位: return を書けて、ループの深さも 0 から数える
    let ok = "
        func: f() {
          static: x({ func: g() { let: i(0); while: 1 { i += 1; if: i == 2 { break:; }; }; return: i; } g(); });
          return: x;
        }
        func: __main() { __puti(f()); }
    ";
    assert!(analyze_source(ok).is_ok());
    // 初期化子は外のループの内側でも、ループの深さは 0 から数える
    let message =
        analyze_error_message("func: f() { while: 1 { static: s({ continue:; 0; }); }; }");
    assert!(
        message.contains("continue statement outside of a loop"),
        "{}",
        message
    );
}

#[test]
fn test_exec_context_loop_depth_for_init_and_body() {
    // for の init はループの外、cond / step / body はループの内側
    let message = analyze_error_message(
        "func: f() { for: { let: i(0); break:; } { i < 1; } { i += 1; } { }; }",
    );
    assert!(
        message.contains("break statement outside of a loop"),
        "{}",
        message
    );
    let ok = "func: f() { for: { let: i(0); } { i < 1; } { i += 1; } { break:; }; } func: __main() { f(); }";
    assert!(analyze_source(ok).is_ok());
}

/// 初期化文 `x = ...`（`Expression(Assign(Variable(ref), ...))` / 配列要素への代入）の代入先のグローバル領域のオフセット
fn static_init_target_offset(stmt: &LocatedExecStatement) -> usize {
    let ExecStatement::Expression(expr) = &stmt.statement else {
        panic!("static initializer must be an expression statement");
    };
    let ExecExpression::Operation2(Operator2::Assign, lhs, _) = &expr.expression else {
        panic!("static initializer must be an assignment");
    };
    match &lhs.expression {
        ExecExpression::Variable(id_ref, _) | ExecExpression::ArrayAccess(id_ref, _, _) => {
            assert!(
                id_ref.is_global,
                "static variables must be in the global region"
            );
            id_ref.local_index
        }
        _ => panic!("assignment target must be a variable"),
    }
}

#[test]
fn test_block_static_is_in_global_region() {
    // ブロックの static は is_global の参照になり、ブロックのフレームのスロットを消費しない
    let source = "func: f() { { static: s(3); return: s; }; } func: __main() { __puti(f()); }";
    let scope = analyze_source(source).expect("analyze failed");
    let f = scope.get_function("f").expect("f must exist");
    let block = match &f.block.statements[0].statement {
        ExecStatement::Expression(expr) => match &expr.expression {
            ExecExpression::Block(block) => block,
            _ => panic!("expected a block expression"),
        },
        _ => panic!("expected an expression statement"),
    };
    assert_eq!(block.scope.variable_count, 0);
    match &block.statements[0].statement {
        ExecStatement::Return(Some(expr)) => match &expr.expression {
            ExecExpression::Variable(id_ref, _) => {
                assert!(id_ref.is_global);
                assert_eq!(id_ref.local_index, 0);
            }
            _ => panic!("expected a variable"),
        },
        _ => panic!("expected a return statement"),
    }
    // グローバル領域 = ルートの変数 0 個 + ブロックの static 1 個
    assert_eq!(scope.global_slot_count, 1);
}

#[test]
fn test_function_statics_do_not_use_frame_slots() {
    let source = "let: g; func: f() { static: a(1); let: b; b = a; return: b; } func: __main() { __puti(f()); }";
    let scope = analyze_source(source).expect("analyze failed");
    let f = scope.get_function("f").expect("f must exist");
    assert_eq!(f.block.scope.variable_count, 1, "only b uses a frame slot");
    assert_eq!(scope.global_slot_count, 2, "g and the static a");
    assert_eq!(
        scope.root_scope.variable_count, 1,
        "only g uses a root slot"
    );
}

#[test]
fn test_static_init_statements_are_in_source_order() {
    // r（ルート、オフセット 0）→ f の a → ブロックの b → c の順に、ルートの 1 つの列に入る。
    // オフセットは宣言の走査順に割り当てられる（f の関数スコープの a・c が先、ブロックの b が後）
    let source = "
        static: r(0);
        func: f() { static: a(1); { static: b(2); }; static: c(3); }
        func: __main() { f(); }
    ";
    let scope = analyze_source(source).expect("analyze failed");
    let offsets: Vec<usize> = scope
        .static_init_statements
        .iter()
        .map(static_init_target_offset)
        .collect();
    assert_eq!(offsets, vec![0, 1, 3, 2]);
}

#[test]
fn test_static_declared_in_initializer_is_initialized_first() {
    // static: x({ static: y(4); y + 1; }) の y の初期化文は x より前
    let source = "func: f() { static: x({ static: y(4); y + 1; }); return: x; } func: __main() { __puti(f()); }";
    let scope = analyze_source(source).expect("analyze failed");
    let offsets: Vec<usize> = scope
        .static_init_statements
        .iter()
        .map(static_init_target_offset)
        .collect();
    // x は関数スコープの走査で先に割り当てられ（0）、y は初期化子のブロックの解析で割り当てられる（1）
    assert_eq!(offsets, vec![1, 0]);
}

#[test]
fn test_namespace_local_variable_shadows_namespace_variable() {
    // 名前空間 N の関数の中の `s = 2` は、ローカルの `s` を指す（外側のスコープの N$s ではない）。
    // `return: N$s` は名前空間の変数（グローバル）を指す
    let source = "
        namespace: N { let: s(9); func: f4() { let: s(1); s = 2; return: N$s; } }
        func: __main() { __puti(N$f4()); }
    ";
    let scope = analyze_source(source).expect("analyze failed");
    let f4 = scope.get_function("N$f4").expect("N$f4 must exist");
    // 文 0 は `let: s(1)` の初期化、文 1 が `s = 2`、文 2 が `return: N$s`
    let assign_target = match &f4.block.statements[1].statement {
        ExecStatement::Expression(expr) => match &expr.expression {
            ExecExpression::Operation2(Operator2::Assign, lhs, _) => match &lhs.expression {
                ExecExpression::Variable(id_ref, _) => *id_ref,
                _ => panic!("expected a variable"),
            },
            _ => panic!("expected an assignment"),
        },
        _ => panic!("expected an expression statement"),
    };
    assert!(!assign_target.is_global, "s = 2 must assign the local s");
    assert_eq!(assign_target.scope_depth, 0);
    match &f4.block.statements[2].statement {
        ExecStatement::Return(Some(expr)) => match &expr.expression {
            ExecExpression::Variable(id_ref, _) => assert!(id_ref.is_global),
            _ => panic!("expected a variable"),
        },
        _ => panic!("expected a return statement"),
    }
}

#[test]
fn test_global_slot_allocator_follows_root_variables_and_detects_overflow() {
    let mut slots = analysis_tables::GlobalSlotAllocator::new();
    slots.start(3);
    assert_eq!(slots.allocate(2), Some(3));
    assert_eq!(slots.allocate(1), Some(5));
    assert_eq!(slots.total(), 6);
    // usize に収まらない割り当ては None（意味解析のエラーにする）
    assert_eq!(slots.allocate(usize::MAX), None);
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "global slots must be allocated after start")]
fn test_global_slot_allocator_rejects_allocation_before_start() {
    let mut slots = analysis_tables::GlobalSlotAllocator::new();
    let _ = slots.allocate(1);
}

/// 名前の重複エラーの位置（文字インデックス）を返す。重複エラー以外なら panic
fn duplicate_name_error_position(source: &str) -> Option<usize> {
    let errors = match analyze_source(source) {
        Ok(_) => panic!("expected a duplicate name error: {}", source),
        Err(errors) => errors,
    };
    assert_eq!(errors.len(), 1, "{}", source);
    assert!(
        errors[0].message.contains("is already used"),
        "{}: {}",
        source,
        errors[0].message
    );
    errors[0].code_pointer
}

#[test]
fn test_duplicate_function_in_block_has_location() {
    let source = "{ func: k(){} func: k(){} }; func: __main() {}";
    let expected = source.find("func: k(){} }").unwrap();
    assert_eq!(duplicate_name_error_position(source), Some(expected));
}

#[test]
fn test_variable_and_function_with_same_name_in_block_has_location() {
    // 関数を先に登録するので、変数の宣言の方が重複になる
    let source = "{ let: k(1); func: k(){} }; func: __main() {}";
    let expected = source.find("let: k").unwrap();
    assert_eq!(duplicate_name_error_position(source), Some(expected));
}

#[test]
fn test_duplicate_function_in_function_scope_has_location() {
    let source = "func: f() { func: k(){} func: k(){} } func: __main() {}";
    let expected = source.find("func: k(){} }").unwrap();
    assert_eq!(duplicate_name_error_position(source), Some(expected));
}

#[test]
fn test_duplicate_function_in_root_has_location() {
    let source = "func: k(){} func: k(){} func: __main() {}";
    let expected = source.find("func: k(){} func: __main").unwrap();
    assert_eq!(duplicate_name_error_position(source), Some(expected));
}

#[test]
fn test_duplicate_argument_has_function_location() {
    // 引数ごとの位置は AST に無いので、関数宣言の位置
    let source = "func: f(a, a) {} func: __main() {}";
    let expected = source.find("func: f").unwrap();
    assert_eq!(duplicate_name_error_position(source), Some(expected));
}

#[test]
fn test_argument_and_local_variable_with_same_name_has_location() {
    let source = "func: f(a) { let: a; } func: __main() {}";
    let expected = source.find("let: a").unwrap();
    assert_eq!(duplicate_name_error_position(source), Some(expected));
}

/// mixed return types のエラーの位置（文字インデックス）を返す。それ以外のエラーなら panic
fn mixed_return_error_position(source: &str) -> Option<usize> {
    let errors = match analyze_source(source) {
        Ok(_) => panic!("expected a mixed return types error: {}", source),
        Err(errors) => errors,
    };
    assert_eq!(errors.len(), 1, "{}", source);
    assert!(
        errors[0].message.contains("mixed return types"),
        "{}: {}",
        source,
        errors[0].message
    );
    errors[0].code_pointer
}

#[test]
fn test_mixed_return_types_has_function_location() {
    let source = "func: __main() {} func: f() { if: 1 { return: 1; }; }";
    let expected = source.find("func: f").unwrap();
    assert_eq!(mixed_return_error_position(source), Some(expected));
}

#[test]
fn test_mixed_return_types_with_int_annotation_has_function_location() {
    let source = "func: __main() {} func: f()@int { if: 1 { return: 1; }; }";
    let expected = source.find("func: f").unwrap();
    assert_eq!(mixed_return_error_position(source), Some(expected));
}

#[test]
fn test_mixed_return_types_in_namespace_has_function_location() {
    let source = "func: __main() {} namespace: N { func: f() { if: 1 { return: 1; }; } }";
    let expected = source.find("func: f").unwrap();
    assert_eq!(mixed_return_error_position(source), Some(expected));
}

/// `__main` の式文を順に返す（変数の初期化の代入文を含む）
fn main_expressions(program: &Program) -> Vec<&LocatedExecExpression> {
    let main = program.get_function("__main").expect("__main must exist");
    main.block
        .statements
        .iter()
        .filter_map(|stmt| match &stmt.statement {
            ExecStatement::Expression(expr) => Some(expr.as_ref()),
            _ => None,
        })
        .collect()
}

/// 参照型の変数・演算の型推論（`&` は参照先の型を持ち、`+`・`-` は参照型を保つ）
#[test]
fn test_ref_type_inference() {
    let source = "
        struct: P(f, g);
        func: __main() {
          let: s@P(1, 2);
          let: x(0);
          let: arr[3];
          let: r@&P(&s);
          &s; &x; &arr;
          r + 1; 1 + r; r - 1; r - r;
        }
    ";
    let program = analyze_source(source).expect("analyze failed");
    let exprs = main_expressions(&program);
    // 変数の初期化の文の後に、7 つの式文が続く
    let types: Vec<ValueType> = exprs[exprs.len() - 7..]
        .iter()
        .map(|e| e.infer_type(&[]))
        .collect();
    let ref_p = ValueType::Ref(Box::new(ValueType::Struct(0)));
    let ref_int = ValueType::Ref(Box::new(ValueType::Int));
    assert_eq!(
        types,
        vec![
            ref_p.clone(),
            ref_int.clone(),
            ref_int,
            ref_p.clone(),
            ref_p.clone(),
            ref_p,
            ValueType::Int,
        ]
    );
}

/// struct への参照のデリファレンスは struct 型の TypeAssertion に、int への参照は Deref のまま
#[test]
fn test_ref_deref_conversion() {
    let source = "
        struct: P(f, g);
        func: __main() {
          let: s@P(1, 2);
          let: x(0);
          let: r@&P(&s);
          let: q@&int(&x);
          (*r).f;
          *q;
        }
    ";
    let program = analyze_source(source).expect("analyze failed");
    let exprs = main_expressions(&program);
    let [.., field_expr, deref_int] = exprs.as_slice() else {
        panic!("__main must have expression statements");
    };
    let ExecExpression::StructFieldAccess(base, _, _, _) = &field_expr.expression else {
        panic!("(*r).f must be a struct field access");
    };
    assert!(matches!(
        &base.expression,
        ExecExpression::TypeAssertion(_, ValueType::Struct(0))
    ));
    assert!(matches!(
        &deref_int.expression,
        ExecExpression::Operation1(Operator1::Deref, _)
    ));
    assert_eq!(deref_int.infer_type(&[]), ValueType::Int);
}

/// `r.f` は base の参照を struct 型の TypeAssertion で包んだフィールドアクセスになる
#[test]
fn test_ref_field_access_wraps_base() {
    let source = "
        struct: P(f, g);
        func: __main() {
          let: s@P(1, 2);
          let: r@&P(&s);
          r.g;
        }
    ";
    let program = analyze_source(source).expect("analyze failed");
    let exprs = main_expressions(&program);
    let field_expr = exprs.last().expect("r.g must be converted");
    let ExecExpression::StructFieldAccess(base, offset, _, _) = &field_expr.expression else {
        panic!("r.g must be a struct field access");
    };
    assert_eq!(*offset, 1);
    let ExecExpression::TypeAssertion(inner, ValueType::Struct(0)) = &base.expression else {
        panic!("the base must be wrapped in a struct type assertion");
    };
    assert!(matches!(
        &inner.expression,
        ExecExpression::Variable(_, ValueType::Ref(_))
    ));
}

/// 型の互換性: int と参照型は相互に可、異なる参照型どうしは不可、配列は値の位置の型（int）にしてから比べる
#[test]
fn test_ref_assignable() {
    let int = ValueType::Int;
    let ref_p = ValueType::Ref(Box::new(ValueType::Struct(0)));
    let ref_q = ValueType::Ref(Box::new(ValueType::Struct(1)));
    let ref_int = ValueType::Ref(Box::new(ValueType::Int));
    let array = ValueType::Array(Box::new(ValueType::Int), 3);
    assert!(ref_p.is_assignable_from(&int));
    assert!(int.is_assignable_from(&ref_p));
    assert!(ref_p.is_assignable_from(&ref_p));
    assert!(!ref_p.is_assignable_from(&ref_q));
    assert!(!ref_p.is_assignable_from(&ref_int));
    assert!(!int.is_assignable_from(&ValueType::Struct(0)));
    // 配列の変数の初期化（`let: a@int[3](5)`）は不可。代入は配列を値の位置の型にして比べる
    assert!(!array.is_assignable_from(&int));
    assert!(!int.is_assignable_from(&array));
    assert!(int.is_assignable_from(&array.as_value_type()));
    assert!(array.as_value_type().is_assignable_from(&ref_int));
}

/// if/else の型のマージ: 同じスカラーならその型、異なるスカラーなら int、それ以外は void
#[test]
fn test_value_type_merge() {
    let ref_p = ValueType::Ref(Box::new(ValueType::Struct(0)));
    let ref_q = ValueType::Ref(Box::new(ValueType::Struct(1)));
    assert_eq!(ref_p.clone().merge(ref_p.clone()), ref_p.clone());
    assert_eq!(ref_p.clone().merge(ref_q), ValueType::Int);
    assert_eq!(ref_p.clone().merge(ValueType::Int), ValueType::Int);
    assert_eq!(ValueType::Int.merge(ValueType::Int), ValueType::Int);
    assert_eq!(ref_p.merge(ValueType::Void), ValueType::Void);
    assert_eq!(
        ValueType::Struct(0).merge(ValueType::Struct(0)),
        ValueType::Void
    );
}

/// ソースの最初の関数宣言の本体を返す（テスト用）
fn first_function_body(source: &str) -> Vec<LocatedStatement> {
    let tokens = crate::parse_to_tokens(&source.to_string()).expect("tokenize failed");
    let tree = crate::parse_to_tree(&tokens).expect("parse failed");
    tree.into_iter()
        .find_map(|stmt| match stmt.statement {
            Statement::FunctionDeclaration(_, _, body, _) => Some(body),
            _ => None,
        })
        .expect("a function declaration must exist")
}

/// 戻り値の型の推論の走査が、文・式のすべての部分の return: 値; を見つける
#[test]
fn test_has_return_statement_finds_nested_returns() {
    let cases = [
        "let: a({ return: 1; });",
        "__puti({ return: 1; });",
        "let: x(1 + { return: 1; });",
        "let: x(-{ return: 1; });",
        "let: x(!{ return: 1; });",
        "while: { return: 1; } { };",
        "while: 1 { return: 1; };",
        "for: { let: i({ return: 1; }); } { 0; } { } { };",
        "namespace: N { return: 1; }",
        "if: { return: 1; } { };",
        "let: a[3]; a[{ return: 1; }];",
        "let: a[3]([1, { return: 1; }, 3]);",
        "struct: P(f); let: s@P(struct: P({ return: 1; }));",
        "({ return: 1; })@int;",
        "struct: P(f); let: a[2]; (a)@P.f; ({ return: 1; })@P.f;",
        "struct: P(g@int[2]); let: a[2]; (a)@P.g[{ return: 1; }];",
    ];
    for body in cases {
        let source = format!("func: f() {{ {} }}", body);
        assert!(
            return_analysis::has_return_statement(&first_function_body(&source)),
            "return must be found in: {}",
            body
        );
    }
}

/// ネストした関数・テンプレートの本体、static の初期化子、値の無い return は数えない
#[test]
fn test_has_return_statement_skips_other_functions() {
    let cases = [
        "func: g() { return: 1; }",
        "namespace: N { func: g() { return: 1; } }",
        "func: g(x), alias: constexpr: n { return: n; }",
        "static: s({ return: 1; });",
        "return:;",
        "let: a(1); __puti(a);",
    ];
    for body in cases {
        let source = format!("func: f() {{ {} }}", body);
        assert!(
            !return_analysis::has_return_statement(&first_function_body(&source)),
            "return must not be counted in: {}",
            body
        );
    }
}

/// エラーが 1 件以上あり、先頭が `message` を含むことを確かめて、その位置（文字インデックス）を返す
fn first_error_position(source: &str, message: &str) -> Option<usize> {
    let errors = match analyze_source(source) {
        Ok(_) => panic!("expected an error '{}': {}", message, source),
        Err(errors) => errors,
    };
    assert!(
        errors[0].message.contains(message),
        "{}: {}",
        source,
        errors[0].message
    );
    errors[0].code_pointer
}

#[test]
fn test_undefined_struct_type_in_variable_declaration_has_location() {
    let source = "func: __main() { let: x@Undef; }";
    let expected = source.find("let: x").unwrap();
    assert_eq!(
        first_error_position(source, "undefined struct type 'Undef'"),
        Some(expected)
    );
}

#[test]
fn test_undefined_struct_type_in_cast_has_location() {
    let source = "func: __main() { let: x(1); x = (x)@Undef; }";
    let position = first_error_position(source, "undefined struct type 'Undef'")
        .expect("the cast error must have a location");
    // キャスト式の範囲（`(x)@Undef`）のどこか
    let cast_start = source.find("(x)@Undef").unwrap();
    assert!(
        (cast_start..cast_start + "(x)@Undef".len()).contains(&position),
        "{}",
        position
    );
}

#[test]
fn test_circular_constexpr_has_definition_location() {
    let source = "constexpr: a(b); constexpr: b(a); func: __main() {}";
    let errors = match analyze_source(source) {
        Ok(_) => panic!("expected a circular constexpr error"),
        Err(errors) => errors,
    };
    assert!(!errors.is_empty());
    for e in &errors {
        assert!(
            e.message.contains("circular constexpr reference"),
            "{}",
            e.message
        );
        assert!(e.code_pointer.is_some(), "{}", e.message);
    }
}
