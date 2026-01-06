use jsonschema::JSONSchema;
use once_cell::sync::Lazy;
use serde_json::Value;

static STATUS_SCHEMA: &str = include_str!("../docs/status_schema.json");
static AUDIT_SCHEMA: &str = include_str!("../docs/audit_schema.json");
static HEARTBEAT_SCHEMA: &str = include_str!("../docs/heartbeat_schema.json");
static PROJECT_STATUS_SCHEMA: &str = include_str!("../docs/project_status_schema.json");
static UPDATE_STATUS_SCHEMA: &str = include_str!("../docs/update_status_schema.json");

static STATUS_VALIDATOR: Lazy<JSONSchema> = Lazy::new(|| {
    let v: Value = serde_json::from_str(STATUS_SCHEMA).expect("invalid status schema");
    JSONSchema::compile(&v).expect("status schema compile")
});
static AUDIT_VALIDATOR: Lazy<JSONSchema> = Lazy::new(|| {
    let v: Value = serde_json::from_str(AUDIT_SCHEMA).expect("invalid audit schema");
    JSONSchema::compile(&v).expect("audit schema compile")
});
static HEARTBEAT_VALIDATOR: Lazy<JSONSchema> = Lazy::new(|| {
    let v: Value = serde_json::from_str(HEARTBEAT_SCHEMA).expect("invalid heartbeat schema");
    JSONSchema::compile(&v).expect("heartbeat schema compile")
});
static PROJECT_STATUS_VALIDATOR: Lazy<JSONSchema> = Lazy::new(|| {
    let v: Value =
        serde_json::from_str(PROJECT_STATUS_SCHEMA).expect("invalid project status schema");
    JSONSchema::compile(&v).expect("project status schema compile")
});
static UPDATE_STATUS_VALIDATOR: Lazy<JSONSchema> = Lazy::new(|| {
    let v: Value =
        serde_json::from_str(UPDATE_STATUS_SCHEMA).expect("invalid update status schema");
    JSONSchema::compile(&v).expect("update status schema compile")
});

pub fn validate_status(value: &Value) -> Result<(), String> {
    validate(&STATUS_VALIDATOR, value)
}

pub fn validate_audit(value: &Value) -> Result<(), String> {
    validate(&AUDIT_VALIDATOR, value)
}

pub fn validate_heartbeat(value: &Value) -> Result<(), String> {
    validate(&HEARTBEAT_VALIDATOR, value)
}

pub fn validate_project_status(value: &Value) -> Result<(), String> {
    validate(&PROJECT_STATUS_VALIDATOR, value)
}

pub fn validate_update_status(value: &Value) -> Result<(), String> {
    validate(&UPDATE_STATUS_VALIDATOR, value)
}

fn validate(validator: &JSONSchema, value: &Value) -> Result<(), String> {
    if let Err(errors) = validator.validate(value) {
        let msg = errors.map(|e| e.to_string()).collect::<Vec<_>>().join("; ");
        return Err(msg);
    }
    Ok(())
}
