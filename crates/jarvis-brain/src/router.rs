use serde::Deserialize;
// Each variant defines both the strict decoder and the corresponding grammar arm.
macro_rules! schema {
    ($($variant:ident = $name:literal { $($field:ident),* }),* $(,)?) => {
        #[derive(Deserialize)]
        #[serde(tag="tool",content="args",deny_unknown_fields)]
        pub(crate) enum Tool {
            $(#[serde(rename=$name)] $variant { $($field:String),* }),*
        }
        impl Tool {
            fn valid_fields(&self)->bool {
                match self {
                    $(Self::$variant { $($field),* } => true $(&& valid_field($field))*,)*
                }
            }
        }
        pub(crate) fn fields() -> serde_json::Value {
            serde_json::json!({$($name: [$(stringify!($field)),*]),*})
        }
        pub fn grammar()->String{
            let mut arms=vec![];
            $(
                let fields:&[&str]=&[$(stringify!($field)),*];
                let args=fields.iter().map(|k|format!(r#""\"{k}\":" string"#)).collect::<Vec<_>>().join(" \",\" ");
                arms.push(format!(r#""{{\"tool\":\"{}\",\"args\":{{" {} "}}}}""#,$name,args));
            )*
            format!("root ::= {}\n",arms.join(" | "))+r#"string ::= "\"" [^"\\\x00-\x1F]{1,512} "\""
"#
        }
    };
}
schema! {
 Remember="remember"{text},Recall="recall"{query},Search="search"{query},
 Remind="remind"{when,text},Schedule="schedule"{when,text},
 VaultGet="vault_get"{label},VaultPut="vault_put"{label,value},
 Device="device"{action},Cloud="cloud"{mode},Chat="chat"{},Abstain="abstain"{},Clarify="clarify"{}
}
#[test]
fn grammar_matches_schema() {
    assert_eq!(grammar(), include_str!("../../../prompts/router.gbnf"));
}

// Serde also accepts positional arrays for structs. Require named arguments here.
pub(crate) fn decode(s: &str) -> Option<Tool> {
    let object = serde_json::from_str::<serde_json::Value>(s).ok()?;
    object.get("args")?.as_object()?;
    let tool: Tool = serde_json::from_str(s).ok()?;
    tool.valid_fields().then_some(tool)
}
fn valid_field(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 512 && !s.chars().any(char::is_control)
}
