use jsonschema::JSONSchema;
use once_cell::sync::Lazy;
use serde_json::Value;

static SCHEMA_JSON: &str = include_str!("../docs/compose_schema.json");

static COMPOSE_SCHEMA: Lazy<JSONSchema> = Lazy::new(|| {
    let v: Value = serde_json::from_str(SCHEMA_JSON).expect("invalid compose schema json");
    JSONSchema::compile(&v).expect("invalid compose schema")
});

pub fn validate(spec: &Value) -> Result<(), String> {
    if let Err(errors) = COMPOSE_SCHEMA.validate(spec) {
        let msg = errors.map(|e| e.to_string()).collect::<Vec<_>>().join("; ");
        return Err(msg);
    }
    Ok(())
}
