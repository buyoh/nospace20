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
            Some(ArraySize::Literal(3)), // array size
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
            Some(ArraySize::Literal(3)),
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
            Some(ArraySize::Literal(3)),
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
            Some(ArraySize::Literal(3)),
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
            Some(ArraySize::Literal(3)),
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
            Some(ArraySize::Literal(3)),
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
            Some(ArraySize::Literal(3)),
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
fn test_block_nested_func_array_access_to_enclosing_block_array_is_error() {
    // ブロック内の関数 g の a[1] は、ブロックの非 static 配列 a[3]（関数の境界の外）を先に見つけるので
    // エラーになる。以前は a[3] を読み飛ばして、グローバル配列 a[5] に黙って解決していた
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
    let message = analyze_error_message(source);
    assert!(
        message.contains("cannot reference non-static variable 'a' declared outside the function"),
        "unexpected message: {}",
        message
    );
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

#[test]
fn test_exec_context_loop_depth_for_cond_and_step() {
    // for の cond・step もループの内側（while の条件と同じく break / continue を書ける）
    let cond_ok = "func: f() { for: { let: i(0); } { if: i == 1 { break:; }; i < 3; } { i += 1; } { }; } func: __main() { f(); }";
    assert!(analyze_source(cond_ok).is_ok());
    let step_ok = "func: f() { for: { let: i(0); } { i < 3; } { i += 1; if: i == 1 { continue:; }; } { }; } func: __main() { f(); }";
    assert!(analyze_source(step_ok).is_ok());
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

/// エラーがちょうど 1 件で、`message` を含み、位置が `source` の中の `anchor` の開始位置であることを確かめる
fn assert_single_error_at(source: &str, message: &str, anchor: &str) {
    let errors = match analyze_source(source) {
        Ok(_) => panic!("expected an error '{}': {}", message, source),
        Err(errors) => errors,
    };
    let messages: Vec<String> = errors.iter().map(|e| e.message.to_string()).collect();
    assert_eq!(errors.len(), 1, "{}: {:?}", source, messages);
    assert!(
        errors[0].message.contains(message),
        "{}: {}",
        source,
        errors[0].message
    );
    assert_eq!(
        errors[0].code_pointer,
        Some(source.find(anchor).expect("anchor must be in the source")),
        "{}: {}",
        source,
        errors[0].message
    );
}

#[test]
fn test_struct_recursive_definition_has_location_and_single_error() {
    assert_single_error_at(
        "struct: P(a@P); func: __main() {}",
        "recursive struct definition 'P'",
        "struct: P",
    );
    // P → Q → P の順に解決し、巡回 1 つにつき 1 件
    assert_single_error_at(
        "struct: P(a@Q); struct: Q(b@P); func: __main() {}",
        "recursive struct definition 'P'",
        "struct: P",
    );
}

#[test]
fn test_struct_void_field_has_location() {
    for source in [
        "struct: P(a@void); func: __main() {}",
        "struct: P(a@void[3]); func: __main() {}",
        "struct: P(a@void[2][3]); func: __main() {}",
    ] {
        assert_single_error_at(source, "field 'a' in 'P' cannot be void", "struct: P");
    }
}

#[test]
fn test_struct_failed_definition_is_not_resolved_again() {
    // A・B が P を参照しても、P の失敗は 1 回だけ報告する
    assert_single_error_at(
        "struct: A(x@P); struct: B(y@P); struct: P(a@void); func: __main() {}",
        "field 'a' in 'P' cannot be void",
        "struct: P",
    );
}

#[test]
fn test_struct_zero_size_field_is_error() {
    for source in [
        "struct: E(); struct: P(a@E, b); func: __main() {}",
        "struct: E(); struct: P(a@E[3]); func: __main() {}",
    ] {
        assert_single_error_at(source, "field 'a' in 'P' has size 0", "struct: P");
    }
}

#[test]
fn test_struct_empty_struct_variable_is_allowed() {
    assert!(analyze_source("struct: E(); func: __main() { let: e@E; }").is_ok());
}

#[test]
fn test_struct_undefined_field_type_has_location() {
    // 先頭の struct ではなく、フィールドを持つ struct（P）の宣言の位置
    assert_single_error_at(
        "struct: Q(x); struct: P(a@Undef); func: __main() {}",
        "undefined struct type 'Undef'",
        "struct: P",
    );
}

#[test]
fn test_struct_size_overflow_has_location() {
    assert_single_error_at(
        "struct: P(a[9223372036854775807], b[9223372036854775807], c[9223372036854775807]); func: __main() {}",
        "size of struct 'P' is too large",
        "struct: P",
    );
    assert_single_error_at(
        "struct: S(d@int[4611686018427387904]); struct: T(x@S[8]); func: __main() {}",
        "size of a field in 'T' is too large",
        "struct: T",
    );
}

#[test]
fn test_struct_in_inner_scope_can_use_outer_struct() {
    for source in [
        "struct: P(x); func: __main() { struct: Q(p@P); let: q@Q; }",
        "struct: P(x); func: __main() { { struct: Q(p@P[2]); let: q@Q; }; }",
    ] {
        if let Err(errors) = analyze_source(source) {
            panic!("{}: {:?}", source, errors);
        }
    }
}

#[test]
fn test_scope_total_size_overflow_has_location() {
    // a + b = 2^64 - 2 は usize に収まり、c で溢れる（usize で判定する現在の実装に依存。
    // spec と WS コンパイラの上限は 64bit 符号付き整数）
    assert_single_error_at(
        "func: __main() { let: a[9223372036854775807]; let: b[9223372036854775807]; let: c[9223372036854775807]; }",
        "total size of variables in a scope is too large (at 'c')",
        "let: c",
    );
}

#[test]
fn test_struct_errors_in_inner_scope_have_location() {
    // 外側の空の struct をフィールドにする（外側の struct は解決済みとして扱い、サイズ 0 の検査は行う）
    assert_single_error_at(
        "struct: E(); func: __main() { struct: Q(e@E); }",
        "field 'e' in 'Q' has size 0",
        "struct: Q",
    );
    // 内側のスコープの巡回も 1 件
    assert_single_error_at(
        "func: __main() { struct: Q(a@R); struct: R(b@Q); }",
        "recursive struct definition 'Q'",
        "struct: Q",
    );
}

/// 関数 `func_name` の `index` 番目の文が `return: 式;` であることを確かめ、その式を返す
fn return_expression<'p>(
    program: &'p Program,
    func_name: &str,
    index: usize,
) -> &'p ExecExpression {
    let func = program
        .get_function(func_name)
        .unwrap_or_else(|| panic!("{} must exist", func_name));
    match &func.block.statements[index].statement {
        ExecStatement::Return(Some(expr)) => &expr.expression,
        _ => panic!("statement {} of {} must be a return", index, func_name),
    }
}

#[test]
fn test_scope_first_lookup_inner_variable_hides_outer_constexpr() {
    // 関数の本体の変数 c は、ルートの constexpr c を隠す（以前は constexpr を全スコープで先に探していた）
    let program = analyze_source(
        "constexpr: c(5); func: f() { let: c(9); return: c; } func: g() { return: c; } func: __main() { }",
    )
    .expect("analyze failed");
    match return_expression(&program, "f", 1) {
        ExecExpression::Variable(id_ref, _) => {
            assert!(!id_ref.is_global);
            assert_eq!(id_ref.scope_depth, 0);
        }
        _ => panic!("c in f must resolve to the local variable"),
    }
    // 同名の変数が無い関数では constexpr のまま
    assert!(matches!(
        return_expression(&program, "g", 0),
        ExecExpression::Factor(5)
    ));
}

#[test]
fn test_scope_first_lookup_hides_constexpr_in_own_initializer() {
    // `let: c(c + 1)` の右辺の c も、ホイスティングされたローカル変数を指す（外側の constexpr ではない）
    let program = analyze_source(
        "constexpr: c(5); func: f() { let: c(c + 1); return: c; } func: __main() { }",
    )
    .expect("analyze failed");
    let f = program.get_function("f").expect("f must exist");
    let rhs = match &f.block.statements[0].statement {
        ExecStatement::Expression(expr) => match &expr.expression {
            ExecExpression::Operation2(Operator2::Assign, _, rhs) => &rhs.expression,
            _ => panic!("expected the initialization"),
        },
        _ => panic!("expected an expression statement"),
    };
    match rhs {
        ExecExpression::Operation2(Operator2::Plus, left, _) => {
            assert!(matches!(left.expression, ExecExpression::Variable(_, _)))
        }
        _ => panic!("expected c + 1"),
    }
}

#[test]
fn test_scope_first_lookup_inner_constexpr_hides_outer_alias() {
    // 内側の constexpr y は、外側の alias y（x を指す）を隠す
    let program = analyze_source(
        "let: x(1); alias: y(x); func: f() { constexpr: y(7); return: y; } func: __main() { }",
    )
    .expect("analyze failed");
    assert!(matches!(
        return_expression(&program, "f", 0),
        ExecExpression::Factor(7)
    ));
}

#[test]
fn test_name_kind_mismatch_errors_have_location() {
    // 値の位置の関数・呼び出しの位置の変数は、名前を書いた位置のエラーになる
    assert_single_error_at(
        "func: f() { return: 1; } func: __main() { __puti( f ); }",
        "'f' is a function and cannot be used as a value",
        "f );",
    );
    assert_single_error_at(
        "func: __main() { let: x(1); __puti( x() ); }",
        "'x' is not a function",
        "x() );",
    );
    // alias を経由した場合は、参照先の名前も出す
    assert_single_error_at(
        "func: __main() { let: v(1); alias: g(v); __puti( g() ); }",
        "'g' (alias of 'v') is not a function",
        "g() );",
    );
}

#[test]
fn test_same_scope_name_conflicts_are_all_reported_at_the_constexpr_or_alias() {
    // constexpr・alias が関わる同じスコープの重複は、constexpr・alias の宣言の位置に、まとめて報告する
    let source =
        "func: __main() { let: a(1); let: x(2); constexpr: a(3); constexpr: b(4); alias: b(x); }";
    let errors = analyze_source(source).err().expect("analysis must fail");
    let reported: Vec<(Option<usize>, String)> = errors
        .iter()
        .map(|e| (e.code_pointer, e.message.to_string()))
        .collect();
    assert_eq!(
        reported,
        vec![
            (
                source.find("constexpr: a(3)"),
                "semantic error: the name 'a' is already used".to_string()
            ),
            (
                source.find("alias: b(x)"),
                "semantic error: the name 'b' is already used".to_string()
            ),
        ]
    );
}

#[test]
fn test_declared_variable_resolving_to_another_declaration_is_error() {
    // 関数の本体の中の名前空間では、constexpr の登録名（相対の A$c）が変数 c より先の候補になる。
    // 登録名が違うので重複の検査では捕まらず、変数の宣言の位置でエラーにする（登録名の不一致による既知の問題）
    assert_single_error_at(
        "namespace: A { func: f() { namespace: A { constexpr: c(1); } let: c(2); return: c; } } func: __main() { }",
        "variable 'c' conflicts with constexpr 'c'",
        "let: c(2)",
    );
}

#[test]
fn test_alias_target_is_looked_up_from_the_declaration_of_the_alias() {
    // alias y の参照先 x は、y を宣言したルートから探す。使う位置（f のブロック）の同名の変数 x には解決されない
    let program = analyze_source(
        "let: x(1); alias: y(x); func: f() { { let: x(2); return: y; }; } func: __main() { }",
    )
    .expect("analyze failed");
    let f = program.get_function("f").expect("f must exist");
    let block = match &f.block.statements[0].statement {
        ExecStatement::Expression(expr) => match &expr.expression {
            ExecExpression::Block(block) => block,
            _ => panic!("expected a block"),
        },
        _ => panic!("expected an expression statement"),
    };
    match &block.statements[1].statement {
        ExecStatement::Return(Some(expr)) => match &expr.expression {
            ExecExpression::Variable(id_ref, _) => {
                assert!(id_ref.is_global, "y must refer to the global x")
            }
            _ => panic!("expected a variable"),
        },
        _ => panic!("expected a return statement"),
    }
}

#[test]
fn test_alias_to_inaccessible_variable_reports_the_alias() {
    // alias が指す実体（outer のローカル変数）を inner から参照できない。エラーには alias の名前も出す
    assert_single_error_at(
        "let: x(0); func: outer() { let: x(1); alias: y(x); func: inner() { return: y ; } } func: __main() { }",
        "cannot reference non-static variable 'x' declared outside the function (referenced through alias 'y')",
        "y ;",
    );
}

#[test]
fn test_circular_alias_across_scopes_is_detected() {
    // 同じスコープの巡回は、たどった alias（スコープと登録名）で検出する
    assert_single_error_at(
        "func: __main() { alias: a(b); alias: b(c); alias: c(a); __puti( a ); }",
        "circular alias reference detected: 'a'",
        "a );",
    );
}

/// constexpr の評価のテスト用の `ConstexprNameSource`（同じスコープ・外側のスコープの名前を表で差し替える）
struct StubConstexprNames {
    /// 同じスコープの登録名 → 引いた結果
    same_scope: BTreeMap<String, fn() -> constexpr::SameScopeName>,
    /// 外側のスコープの（名前空間, 名前）→ 引いた結果
    outer: BTreeMap<(String, String), fn() -> constexpr::OuterName>,
}

impl constexpr::ConstexprNameSource for StubConstexprNames {
    fn lookup_same_scope(&self, registered_name: &str) -> constexpr::SameScopeName {
        self.same_scope
            .get(registered_name)
            .map_or(constexpr::SameScopeName::NotFound, |make| make())
    }

    fn lookup_outer(&self, namespace: &[String], name: &str) -> constexpr::OuterName {
        self.outer
            .get(&(namespace.join("$"), name.to_string()))
            .map_or(constexpr::OuterName::NotFound, |make| make())
    }
}

/// ソースの文の列の constexpr を、スタブの名前の探索で評価する
fn evaluate_constexprs_with_stub(
    source: &str,
    names: &StubConstexprNames,
) -> Result<BTreeMap<String, i64>, Vec<CodeParseError>> {
    let tokens = crate::parse_to_tokens(&source.to_string()).expect("tokenize failed");
    let tree = crate::parse_to_tree(&tokens).expect("parse failed");
    constexpr::collect_constexpr_table(&tree, &BTreeMap::new(), names, &[])
        .map(|results| results.constants)
}

#[test]
fn test_constexpr_lookup_order_same_scope_then_outer() {
    use constexpr::{OuterName, SameScopeName};
    let mut names = StubConstexprNames {
        same_scope: BTreeMap::new(),
        outer: BTreeMap::new(),
    };
    // 外側のスコープ: A = 10、B = 20、名前空間 N から見た K = 7
    names
        .outer
        .insert((String::new(), "A".to_string()), || OuterName::Constant(10));
    names
        .outer
        .insert((String::new(), "B".to_string()), || OuterName::Constant(20));
    names.outer.insert(("N".to_string(), "K".to_string()), || {
        OuterName::Constant(7)
    });
    // 同じスコープ: alias P → A
    names
        .same_scope
        .insert("P".to_string(), || SameScopeName::Alias("A".to_string()));

    // 同じスコープの constexpr B（= 1）は、外側の B（= 20）より先に見つかる。A は外側、P は alias 経由で外側の A。
    // 名前空間 N の中の K は、名前空間 N を付けて外側に問い合わせる
    let table = evaluate_constexprs_with_stub(
        "constexpr: B(1); constexpr: C(A + B); constexpr: D { P * 2; }; namespace: N { constexpr: E(K); }",
        &names,
    )
    .expect("evaluation failed");
    assert_eq!(table.get("C"), Some(&11));
    assert_eq!(table.get("D"), Some(&20));
    assert_eq!(table.get("N$E"), Some(&7));
}

#[test]
fn test_constexpr_same_scope_variable_is_not_constant_even_if_outer_constexpr_exists() {
    use constexpr::{OuterName, SameScopeName};
    let mut names = StubConstexprNames {
        same_scope: BTreeMap::new(),
        outer: BTreeMap::new(),
    };
    // 同じスコープの変数 c が、外側の constexpr c を隠す（外側には問い合わせない）
    names
        .same_scope
        .insert("c".to_string(), || SameScopeName::NotConstant);
    names
        .outer
        .insert((String::new(), "c".to_string()), || OuterName::Constant(5));
    names
        .outer
        .insert((String::new(), "v".to_string()), || OuterName::NotConstant);
    names.outer.insert((String::new(), "e".to_string()), || {
        OuterName::Error("lookup error".to_string())
    });

    let message_of = |source: &str| {
        evaluate_constexprs_with_stub(source, &names)
            .expect_err("evaluation must fail")
            .iter()
            .map(|e| e.message.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(
        message_of("constexpr: k(c);"),
        "'c' is not a compile-time constant"
    );
    // 外側の変数も定数ではない。見つからない名前は、式形式・ブロック形式でメッセージが違う
    assert_eq!(
        message_of("constexpr: k(v);"),
        "'v' is not a compile-time constant"
    );
    assert_eq!(
        message_of("constexpr: k(u);"),
        "'u' is not a compile-time constant"
    );
    assert_eq!(
        message_of("constexpr: k { u; };"),
        "'u' is not defined in constexpr block"
    );
    // 外側の探索のエラー（参照できない変数など）は、そのメッセージで報告する
    assert_eq!(message_of("constexpr: k(e);"), "lookup error");
}

#[test]
fn test_constexpr_failed_definition_is_not_reported_as_circular() {
    // 評価に失敗した constexpr を別の constexpr から参照しても、巡回参照とは報告しない
    let names = StubConstexprNames {
        same_scope: BTreeMap::new(),
        outer: BTreeMap::new(),
    };
    let errors = evaluate_constexprs_with_stub("constexpr: A(1 / 0); constexpr: B(A + 1);", &names)
        .expect_err("evaluation must fail");
    assert!(errors
        .iter()
        .all(|e| e.message.contains("division by zero")));
}

#[test]
fn test_declared_parameter_resolving_to_another_declaration_is_error() {
    // 引数も `let:` と同じく、名前で引いたときに別の宣言（登録名のずれた constexpr）に当たればエラーにする
    assert_single_error_at(
        "namespace: A { func: f(c) { namespace: A { constexpr: c(1); } return: c; } } func: __main() { }",
        "variable 'c' conflicts with constexpr 'c'",
        "func: f(c)",
    );
}

#[test]
fn test_declared_variable_is_looked_up_only_in_its_own_scope() {
    // 関数の本体の中の名前空間の変数は、登録名（N$x）が候補（A$N$x・A$x・x）とずれて見つからない。
    // 外側のスコープの同名の変数 x には解決しない（以前は黙ってルートの x を初期化していた）
    assert_single_error_at(
        "let: x(7); namespace: A { func: f() { namespace: N { let: x(1); } } } func: __main() { }",
        "undefined variable: x",
        "let: x(1)",
    );
}

#[test]
fn test_builtin_call_is_not_hidden_by_inaccessible_variable() {
    // 関数の境界の外の非 static 変数 __puti は、inner の中の組み込み関数の呼び出しを隠さない
    let program = analyze_source(
        "func: outer() { let: __puti(3); func: inner() { __puti(7); } } func: __main() { }",
    )
    .expect("analyze failed");
    let inner = program.get_function("inner").expect("inner must exist");
    match &inner.block.statements[0].statement {
        ExecStatement::Expression(expr) => assert!(matches!(
            expr.expression,
            ExecExpression::BuiltinFunction(BuiltinFunctionKind::Puti, _)
        )),
        _ => panic!("expected an expression statement"),
    }
    // 値の位置では、参照できない変数のエラーになる
    assert_single_error_at(
        "func: outer() { let: __puti(3); func: inner() { return: __puti ; } } func: __main() { }",
        "cannot reference non-static variable '__puti' declared outside the function",
        "__puti ;",
    );
}

/// 引数付きの `__main` は、宣言した文の位置でエラーになる（`func:` の宣言）
#[test]
fn test_main_with_arguments_error_at_function_declaration() {
    assert_single_error_at(
        "func: f() {}\nfunc: __main(a) { __puti(a); }",
        "function '__main' cannot have arguments",
        "func: __main",
    );
}

/// 引数付きの `__main` がテンプレートのインスタンスで作られたときも、`alias:` の文の位置でエラーになる
#[test]
fn test_main_with_arguments_error_at_template_instantiation() {
    assert_single_error_at(
        "func: m(x), alias: constexpr: n { __puti(x + n); }\nalias: __main(m, 7);",
        "function '__main' cannot have arguments",
        "alias: __main",
    );
}

/// ルートの `__main` だけがエントリポイントになる（関数内・名前空間内の `__main` は使わない）
#[test]
fn test_entry_point_is_root_main_only() {
    let program =
        analyze_source("func: f() { func: __main() {} }\nnamespace: N { func: __main() {} }")
            .expect("a program without a root __main is still analyzed");
    assert_eq!(program.main_function_index, None);

    let program = analyze_source("namespace: N { func: __main() {} }\nfunc: __main() {}")
        .expect("analyze failed");
    let root_main = program
        .symbol_table
        .function_name_to_index
        .get("__main")
        .copied();
    assert!(root_main.is_some());
    assert_eq!(program.main_function_index, root_main);
}
