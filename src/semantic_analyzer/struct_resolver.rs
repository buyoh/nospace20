//! struct 定義の収集と解決（フィールドの型・オフセット・サイズの決定）

use std::collections::BTreeMap;

use super::scope::ScopeBuilder;
use super::types::{StructDefinition, StructField, ValueType};
use crate::{
    base::CodeParseError,
    code_parse_error,
    tree_parser::{LocatedStatement, Statement, StructFieldDecl, TypeSpec},
};

/// 自スコープで宣言した struct の宣言（フィールドと位置）
struct StructDeclEntry {
    fields: Vec<StructFieldDecl>,
    /// struct 宣言の文の開始位置（文字インデックス）。解決のエラーの位置に使う
    location: usize,
}

/// struct の解決状態
enum StructResolveState {
    /// 解決中（巡回の検出に使う）
    Visiting,
    Resolved,
    /// 解決に失敗した（エラーは報告済み）
    Failed,
}

/// スコープの struct 宣言を集め、定義を解決して `scope.struct_definitions` に書き込む
///
/// 親スコープから引き継いだ struct（`scope` に入っているもの）は解決済みとして扱う。
pub(super) fn collect_struct_declarations(
    statements: &[LocatedStatement],
    ns_prefix: &str,
    scope: &mut ScopeBuilder,
) -> Result<(), Vec<CodeParseError>> {
    let mut field_map = BTreeMap::new();
    let mut errors = Vec::new();

    collect_struct_declarations_recursive(
        statements,
        ns_prefix,
        scope,
        &mut field_map,
        &mut errors,
    );

    if !errors.is_empty() {
        return Err(errors);
    }

    let mut resolver = StructResolver {
        field_map: &field_map,
        states: BTreeMap::new(),
        errors: Vec::new(),
    };
    for name in field_map.keys() {
        resolver.resolve(name, scope);
    }

    if !resolver.errors.is_empty() {
        return Err(resolver.errors);
    }
    Ok(())
}

fn collect_struct_declarations_recursive(
    statements: &[LocatedStatement],
    ns_prefix: &str,
    scope: &mut ScopeBuilder,
    field_map: &mut BTreeMap<String, StructDeclEntry>,
    errors: &mut Vec<CodeParseError>,
) {
    for located_stat in statements {
        match &located_stat.statement {
            Statement::StructDeclaration(name, fields) => {
                let mangled = format!("{}{}", ns_prefix, name);
                if !name
                    .chars()
                    .next()
                    .map(|c| c.is_ascii_uppercase())
                    .unwrap_or(false)
                {
                    errors.push(code_parse_error!(
                        located_stat.location.start,
                        "struct name must start with an uppercase letter"
                    ));
                    continue;
                }
                if scope.struct_name_to_index.contains_key(&mangled) {
                    errors.push(code_parse_error!(
                        located_stat.location.start,
                        format!("semantic error: duplicate struct definition '{}'", mangled)
                    ));
                    continue;
                }
                let idx = scope.struct_definitions.len();
                scope.struct_name_to_index.insert(mangled.clone(), idx);
                scope.struct_definitions.push(StructDefinition {
                    name: mangled.clone(),
                    fields: Vec::new(),
                    total_size: 0,
                });
                // バグ: field_map がフィールドしか持たず、解決のエラー（巡回・void のフィールド・サイズ超過など）に
                // 位置が付かなかった。
                // 解決策: struct 宣言の文の位置も保存し、解決のエラーに付ける。
                field_map.insert(
                    mangled,
                    StructDeclEntry {
                        fields: fields.clone(),
                        location: located_stat.location.start,
                    },
                );
            }
            Statement::NamespaceDeclaration(ns_name, body) => {
                let sub_prefix = format!("{}{}$", ns_prefix, ns_name);
                collect_struct_declarations_recursive(body, &sub_prefix, scope, field_map, errors);
            }
            _ => {}
        }
    }
}

/// 1 つのスコープで宣言した struct の定義（フィールドの型・オフセット・サイズ）を解決する
struct StructResolver<'a> {
    /// 自スコープで宣言した struct（マングル名 → 宣言）
    ///
    /// 不変の参照で持つ（`resolve_fields` がフィールドを走査しながら `&mut self` のメソッドを呼ぶため）
    field_map: &'a BTreeMap<String, StructDeclEntry>,
    states: BTreeMap<String, StructResolveState>,
    errors: Vec<CodeParseError>,
}

impl StructResolver<'_> {
    /// struct `name` を解決する。解決できたら true。失敗したら位置付きのエラーを積んで false
    ///
    /// バグ: 解決の失敗を覚えておらず、同じ struct を何度も解決し直して、巡回のエラーが重複していた
    /// （`struct: P(a@P);` で 2 件、`struct: P(a@Q); struct: Q(b@P);` で 8 件）。
    /// 解決策: 状態（解決中・解決済み・失敗）を記録し、失敗した struct は解決し直さない。
    fn resolve(&mut self, name: &str, scope: &mut ScopeBuilder) -> bool {
        // バグ: 関数・ブロック内の struct が外側の struct をフィールドの型にすると、外側の struct は
        // field_map（自スコープの宣言だけ）に無いため missing struct definition になっていた。
        // 解決策: 子スコープは親の struct_definitions を複製して引き継ぎ、それらは親のパス 1a で
        // 解決済みなので、field_map に無い名前は解決済みとして扱う。
        // field_map の参照を写してから引く（entry の借用を self から切り離し、&mut self のメソッドを呼べるようにする）
        let field_map = self.field_map;
        let Some(entry) = field_map.get(name) else {
            return true;
        };
        match self.states.get(name) {
            Some(StructResolveState::Resolved) => return true,
            Some(StructResolveState::Failed) => return false,
            Some(StructResolveState::Visiting) => {
                self.errors.push(code_parse_error!(
                    entry.location,
                    format!("semantic error: recursive struct definition '{}'", name)
                ));
                return false;
            }
            None => {}
        }

        self.states
            .insert(name.to_string(), StructResolveState::Visiting);
        let ok = match self.resolve_fields(name, entry, scope) {
            Some((fields, total_size)) => {
                let idx = *scope.struct_name_to_index.get(name).expect(
                    "a struct in field_map is registered in struct_name_to_index when collected",
                );
                let def = scope
                    .struct_definitions
                    .get_mut(idx)
                    .expect("struct_name_to_index points into struct_definitions");
                def.fields = fields;
                def.total_size = total_size;
                true
            }
            None => false,
        };
        let state = if ok {
            StructResolveState::Resolved
        } else {
            StructResolveState::Failed
        };
        self.states.insert(name.to_string(), state);
        ok
    }

    /// struct `name` のフィールドを解決し、フィールドの一覧と合計サイズを返す。失敗したらエラーを積んで None
    fn resolve_fields(
        &mut self,
        name: &str,
        entry: &StructDeclEntry,
        scope: &mut ScopeBuilder,
    ) -> Option<(Vec<StructField>, usize)> {
        let location = entry.location;
        let mut resolved_fields = Vec::new();
        let mut offset = 0usize;

        for field in &entry.fields {
            let value_type = if let Some(spec) = &field.type_spec {
                self.resolve_type_spec(spec, scope, location)?
            } else if let Some(size) = field.array_size {
                ValueType::Array(Box::new(ValueType::Int), size)
            } else {
                ValueType::Int
            };

            // バグ: void の検査がフィールドの型のトップレベルだけで、`a@void[3]` がエラー無しで通っていた。
            // 解決策: 配列の最も内側の要素型まで見る。
            if matches!(innermost_element_type(&value_type), ValueType::Void) {
                self.errors.push(code_parse_error!(
                    location,
                    format!(
                        "semantic error: field '{}' in '{}' cannot be void",
                        field.name, name
                    )
                ));
                return None;
            }

            let size = value_type_size(
                &value_type,
                name,
                &scope.struct_definitions,
                location,
                &mut self.errors,
            )?;
            // バグ: サイズの失敗と 0 を区別しておらず、空の struct のフィールド（`struct: E(); struct: P(a@E, b);`）で
            // エラー無しに解決が止まり、フィールドが空の P が残って無関係なエラーになっていた。
            // 解決策: サイズ 0 のフィールドはエラーにする（struct の初期化子の展開は値の数を要素のスロット数で
            // 数えないため、サイズ 0 の要素を許すと変数の外に書き込む）。
            if size == 0 {
                self.errors.push(code_parse_error!(
                    location,
                    format!(
                        "semantic error: field '{}' in '{}' has size 0",
                        field.name, name
                    )
                ));
                return None;
            }

            resolved_fields.push(StructField {
                name: field.name.clone(),
                value_type,
                offset,
                size,
            });
            // バグ: 未チェックの `+=` で、巨大なフィールドが並ぶと debug では panic、release では wrap していた。
            // 解決策: checked_add にし、usize に収まらない場合は意味解析エラーにする。
            offset = match offset.checked_add(size) {
                Some(next) => next,
                None => {
                    self.errors.push(code_parse_error!(
                        location,
                        format!("semantic error: size of struct '{}' is too large", name)
                    ));
                    return None;
                }
            };
        }
        Some((resolved_fields, offset))
    }

    /// フィールドの型を解決する。参照する struct も解決する。失敗したらエラーを積んで None
    ///
    /// `location` はフィールドを持つ struct の宣言の位置。
    fn resolve_type_spec(
        &mut self,
        spec: &TypeSpec,
        scope: &mut ScopeBuilder,
        location: usize,
    ) -> Option<ValueType> {
        match spec {
            TypeSpec::Int => Some(ValueType::Int),
            TypeSpec::Void => Some(ValueType::Void),
            TypeSpec::Named(name) => {
                let Some(&idx) = scope.struct_name_to_index.get(name) else {
                    self.errors.push(code_parse_error!(
                        location,
                        format!("semantic error: undefined struct type '{}'", name)
                    ));
                    return None;
                };
                // バグ: 参照先の解決に失敗しても Some を返し、呼び出し元が解決を続けてエラーが重複していた。
                // 解決策: 失敗したら None を返す。
                if !self.resolve(name, scope) {
                    return None;
                }
                Some(ValueType::Struct(idx))
            }
            TypeSpec::Array(inner, size) => {
                let inner_value = self.resolve_type_spec(inner, scope, location)?;
                Some(ValueType::Array(Box::new(inner_value), *size))
            }
            TypeSpec::Ref(_) => Some(ValueType::Int),
        }
    }
}

/// 配列をたどった最も内側の要素型（配列でなければ自身）
fn innermost_element_type(value_type: &ValueType) -> &ValueType {
    match value_type {
        ValueType::Array(inner, _) => innermost_element_type(inner),
        other => other,
    }
}

/// フィールドの型のサイズ（スロット数）を返す。サイズが usize を超えたらエラーを積んで None
///
/// 型の中の struct は解決済み（`resolve_type_spec` が解決するか、親スコープから引き継いだもの）なので、
/// `total_size` を読むだけでよい。
///
/// バグ: ここでも struct を解決し直していたため、巡回のエラーが重複していた。
/// 解決策: 解決は `resolve_type_spec` だけで行い、ここでは読み取りだけにする。
///
/// `struct_name`・`location` はエラーに出す、フィールドを持つ struct の名前と宣言の位置。
fn value_type_size(
    value_type: &ValueType,
    struct_name: &str,
    struct_definitions: &[StructDefinition],
    location: usize,
    errors: &mut Vec<CodeParseError>,
) -> Option<usize> {
    match value_type {
        ValueType::Int => Some(1),
        // void のフィールドは呼び出し元が先に弾くので到達しない
        ValueType::Void => Some(0),
        ValueType::Struct(idx) => Some(
            struct_definitions
                .get(*idx)
                .expect("a struct index in a field type comes from struct_name_to_index of the same scope")
                .total_size,
        ),
        ValueType::Array(inner, size) => {
            let inner_size =
                value_type_size(inner, struct_name, struct_definitions, location, errors)?;
            // バグ: 未チェックの `*` で、debug では panic、release では wrap していた。
            // 解決策: checked_mul にし、usize に収まらない場合はエラーを積んで失敗を返す。
            let total = inner_size.checked_mul(*size);
            if total.is_none() {
                errors.push(code_parse_error!(
                    location,
                    format!(
                        "semantic error: size of a field in '{}' is too large",
                        struct_name
                    )
                ));
            }
            total
        }
    }
}
