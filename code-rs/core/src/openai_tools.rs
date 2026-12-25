use serde::Deserialize;
use serde::Serialize;
use serde::de::{self, Deserializer};
use serde::ser::{SerializeStruct, Serializer};
use serde_json::Value as JsonValue;
use serde_json::json;
use std::collections::BTreeMap;
use std::collections::HashMap;

use crate::agent_tool::create_agent_tool;
use crate::model_family::ModelFamily;
use crate::plan_tool::PLAN_TOOL;
use crate::protocol::AskForApproval;
use crate::protocol::SandboxPolicy;
use code_protocol::dynamic_tools::DynamicToolFunctionSpec;
use code_protocol::dynamic_tools::DynamicToolNamespaceSpec;
use code_protocol::dynamic_tools::DynamicToolNamespaceTool;
use code_protocol::dynamic_tools::DynamicToolSpec;
use code_protocol::openai_models::WebSearchToolType;
use crate::tool_apply_patch::{
    ApplyPatchToolType, create_apply_patch_freeform_tool, create_apply_patch_json_tool,
};
// apply_patch tools are not currently surfaced; keep imports out to avoid warnings.

const DEFAULT_FUNCTION_NAMESPACE: &str = "functions";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ResponsesApiTool {
    pub(crate) name: String,
    pub(crate) description: String,
    /// TODO: Validation. When strict is set to true, the JSON schema,
    /// `required` and `additional_properties` must be present. All fields in
    /// `properties` must be present in `required`.
    pub(crate) strict: bool,
    pub(crate) parameters: JsonSchema,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ResponsesApiNamespace {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) tools: Vec<ResponsesApiNamespaceTool>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "type")]
pub enum ResponsesApiNamespaceTool {
    #[serde(rename = "function")]
    Function(ResponsesApiTool),
    #[serde(rename = "custom")]
    Custom(FreeformTool),
}

fn default_namespace_description(namespace_name: &str) -> String {
    if namespace_name == DEFAULT_FUNCTION_NAMESPACE {
        String::new()
    } else {
        format!("Tools in the {namespace_name} namespace.")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FreeformTool {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) format: FreeformToolFormat,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FreeformToolFormat {
    pub(crate) r#type: String,
    pub(crate) syntax: String,
    pub(crate) definition: String,
}

/// When serialized as JSON, this produces a valid "Tool" in the OpenAI
/// Responses API.
#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "type")]
pub enum OpenAiTool {
    #[serde(rename = "function")]
    Function(ResponsesApiTool),
    #[serde(rename = "namespace")]
    Namespace(ResponsesApiNamespace),
    #[serde(rename = "tool_search")]
    ToolSearch {
        execution: String,
        description: String,
        parameters: JsonSchema,
    },
    #[serde(rename = "local_shell")]
    LocalShell {},
    #[serde(rename = "image_generation")]
    ImageGeneration { output_format: String },
    /// Native Responses API web search tool. Optional fields like `filters`
    /// are serialized alongside the type discriminator.
    #[serde(rename = "web_search")]
    WebSearch(WebSearchTool),
    #[serde(rename = "custom")]
    Freeform(FreeformTool),
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct WebSearchTool {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_web_access: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indexed_web_access: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_content_types: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filters: Option<WebSearchFilters>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_location: Option<WebSearchUserLocation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_context_size: Option<WebSearchContextSize>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct WebSearchFilters {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_domains: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum WebSearchContextSize {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum WebSearchUserLocationType {
    Approximate,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct WebSearchUserLocation {
    #[serde(rename = "type")]
    pub r#type: WebSearchUserLocationType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub country: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub city: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
}

#[derive(Debug, Clone)]
pub enum ConfigShellToolType {
    DefaultShell,
    ShellWithRequest { sandbox_policy: SandboxPolicy },
    ShellCommand { sandbox_policy: SandboxPolicy },
    LocalShell,
    StreamableShell,
}

#[derive(Debug, Clone)]
pub struct ToolsConfig {
    pub shell_type: ConfigShellToolType,
    pub plan_tool: bool,
    #[allow(dead_code)]
    pub apply_patch_tool_type: Option<ApplyPatchToolType>,
    pub web_search_request: bool,
    pub web_search_external: bool,
    pub web_search_indexed: bool,
    pub web_search_tool_type: WebSearchToolType,
    pub image_gen_tool: bool,
    pub search_tool: bool,
    #[allow(dead_code)]
    pub include_view_image_tool: bool,
    pub web_search_allowed_domains: Option<Vec<String>>,
    pub agent_model_allowed_values: Vec<String>,
}

#[allow(dead_code)]
pub(crate) struct ToolsConfigParams<'a> {
    pub(crate) model_family: &'a ModelFamily,
    pub(crate) approval_policy: AskForApproval,
    pub(crate) sandbox_policy: SandboxPolicy,
    pub(crate) include_plan_tool: bool,
    pub(crate) include_apply_patch_tool: bool,
    pub(crate) include_web_search_request: bool,
    pub(crate) use_streamable_shell_tool: bool,
    pub(crate) include_view_image_tool: bool,
}

impl ToolsConfig {
    pub fn new(
        model_family: &ModelFamily,
        approval_policy: AskForApproval,
        sandbox_policy: SandboxPolicy,
        include_plan_tool: bool,
        include_apply_patch_tool: bool,
        include_web_search_request: bool,
        _use_streamable_shell_tool: bool,
        include_view_image_tool: bool,
    ) -> Self {
        // Our fork does not yet enable the experimental streamable shell tool
        // in the tool selection phase. Default to the existing behaviors.
        let use_streamable_shell_tool = false;
        let mut shell_type = select_shell_type_for_platform(
            model_family,
            &sandbox_policy,
            use_streamable_shell_tool,
        );
        if matches!(approval_policy, AskForApproval::OnRequest)
            && !use_streamable_shell_tool
            && !matches!(shell_type, ConfigShellToolType::ShellCommand { .. })
        {
            shell_type = ConfigShellToolType::ShellWithRequest {
                sandbox_policy: sandbox_policy.clone(),
            }
        }

        let apply_patch_tool_type = apply_patch_tool_type_for_platform(
            model_family,
            include_apply_patch_tool,
            cfg!(target_os = "windows"),
        );

        Self {
            shell_type,
            plan_tool: include_plan_tool,
            apply_patch_tool_type,
            web_search_request: include_web_search_request,
            web_search_external: true,
            web_search_indexed: false,
            web_search_tool_type: model_family.web_search_tool_type,
            image_gen_tool: false,
            search_tool: false,
            include_view_image_tool,
            web_search_allowed_domains: None,
            agent_model_allowed_values: Vec::new(),
        }
    }

    // Compatibility constructor used by some tests/upstream calls.
    #[allow(dead_code)]
    pub(crate) fn new_from_params(p: &ToolsConfigParams) -> Self {
        Self::new(
            p.model_family,
            p.approval_policy,
            p.sandbox_policy.clone(),
            p.include_plan_tool,
            p.include_apply_patch_tool,
            p.include_web_search_request,
            p.use_streamable_shell_tool,
            p.include_view_image_tool,
        )
    }
}

fn select_shell_type_for_platform(
    model_family: &ModelFamily,
    sandbox_policy: &SandboxPolicy,
    use_streamable_shell_tool: bool,
) -> ConfigShellToolType {
    if use_streamable_shell_tool {
        return ConfigShellToolType::StreamableShell;
    }

    if model_family.uses_local_shell_tool {
        return ConfigShellToolType::LocalShell;
    }

    // Keep the shell-command contract when the model advertises it. Windows
    // uses the dedicated JSON apply_patch tool independently, so apply_patch
    // support does not require downgrading shell execution to argv semantics.
    let should_use_shell_command = model_family.uses_shell_command_tool;

    if should_use_shell_command {
        ConfigShellToolType::ShellCommand {
            sandbox_policy: sandbox_policy.clone(),
        }
    } else {
        ConfigShellToolType::DefaultShell
    }
}

fn apply_patch_tool_type_for_platform(
    model_family: &ModelFamily,
    include_apply_patch_tool: bool,
    is_windows: bool,
) -> Option<ApplyPatchToolType> {
    if !include_apply_patch_tool {
        return None;
    }

    if is_windows {
        // Grammar-based apply_patch invocations rely on heredocs the native
        // Windows shells cannot parse. Force the JSON/function variant.
        model_family
            .apply_patch_tool_type
            .clone()
            .map(|_| ApplyPatchToolType::Function)
    } else {
        model_family.apply_patch_tool_type.clone()
    }
}

pub(crate) fn create_additional_permissions_schema() -> JsonSchema {
    JsonSchema::Object {
        properties: BTreeMap::from([
            (
                "network".to_string(),
                JsonSchema::Object {
                    properties: BTreeMap::from([(
                        "enabled".to_string(),
                        JsonSchema::Boolean {
                            description: Some(
                                "Set to true to enable network access for this command."
                                    .to_string(),
                            ),
                        },
                    )]),
                    required: None,
                    additional_properties: Some(false.into()),
                },
            ),
            (
                "file_system".to_string(),
                JsonSchema::Object {
                    properties: BTreeMap::from([
                        (
                            "read".to_string(),
                            JsonSchema::Array {
                                items: Box::new(JsonSchema::String {
                                    description: None,
                                    allowed_values: None,
                                }),
                                description: Some(
                                    "Additional filesystem paths to grant read access for this command."
                                        .to_string(),
                                ),
                            },
                        ),
                        (
                            "write".to_string(),
                            JsonSchema::Array {
                                items: Box::new(JsonSchema::String {
                                    description: None,
                                    allowed_values: None,
                                }),
                                description: Some(
                                    "Additional filesystem paths to grant write access for this command."
                                        .to_string(),
                                ),
                            },
                        ),
                    ]),
                    required: None,
                    additional_properties: Some(false.into()),
                },
            ),
            (
                "macos".to_string(),
                JsonSchema::Object {
                    properties: BTreeMap::from([
                        (
                            "preferences".to_string(),
                            JsonSchema::String {
                                description: Some(
                                    "macOS preferences access level for this command."
                                        .to_string(),
                                ),
                                allowed_values: Some(vec![
                                    "none".to_string(),
                                    "read_only".to_string(),
                                    "read_write".to_string(),
                                ]),
                            },
                        ),
                        (
                            "automations".to_string(),
                            JsonSchema::Array {
                                items: Box::new(JsonSchema::String {
                                    description: None,
                                    allowed_values: None,
                                }),
                                description: Some(
                                    "Bundle identifiers that need Apple Events automation access."
                                        .to_string(),
                                ),
                            },
                        ),
                        (
                            "accessibility".to_string(),
                            JsonSchema::Boolean {
                                description: Some(
                                    "Set to true to allow accessibility APIs for this command."
                                        .to_string(),
                                ),
                            },
                        ),
                        (
                            "calendar".to_string(),
                            JsonSchema::Boolean {
                                description: Some(
                                    "Set to true to allow Calendar access for this command."
                                        .to_string(),
                                ),
                            },
                        ),
                    ]),
                    required: None,
                    additional_properties: Some(false.into()),
                },
            ),
        ]),
        required: None,
        additional_properties: Some(false.into()),
    }
}

impl ToolsConfig {
    pub fn set_agent_models(&mut self, models: Vec<String>) {
        self.agent_model_allowed_values = models;
    }

    pub fn agent_models(&self) -> &[String] {
        &self.agent_model_allowed_values
    }
}

/// Whether additional properties are allowed, and if so, any required schema
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum AdditionalProperties {
    Boolean(bool),
    Schema(Box<JsonSchema>),
}

impl From<bool> for AdditionalProperties {
    fn from(b: bool) -> Self {
        Self::Boolean(b)
    }
}

impl From<JsonSchema> for AdditionalProperties {
    fn from(s: JsonSchema) -> Self {
        Self::Schema(Box::new(s))
    }
}

/// Generic JSON‑Schema subset needed for our tool definitions
#[derive(Debug, Clone, PartialEq)]
pub enum JsonSchema {
    Boolean {
        description: Option<String>,
    },
    /// MCP servers mark an optional field as `anyOf: [{"type": "null"}, ...]`.
    Null {
        description: Option<String>,
    },
    String {
        description: Option<String>,
        allowed_values: Option<Vec<String>>,
    },
    /// MCP schema allows "number" | "integer" for Number
    Number {
        description: Option<String>,
    },
    Array {
        items: Box<JsonSchema>,

        description: Option<String>,
    },
    Object {
        properties: BTreeMap<String, JsonSchema>,
        required: Option<Vec<String>>,
        additional_properties: Option<AdditionalProperties>,
    },
    AnyOf {
        variants: Vec<JsonSchema>,
        description: Option<String>,
    },
    OneOf {
        variants: Vec<JsonSchema>,
        description: Option<String>,
    },
    AllOf {
        variants: Vec<JsonSchema>,
        description: Option<String>,
    },
}

impl<'de> Deserialize<'de> for JsonSchema {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        parse_json_schema_value(JsonValue::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

fn parse_json_schema_value(value: JsonValue) -> Result<JsonSchema, String> {
    let JsonValue::Object(mut map) = value else {
        return Err("expected JSON schema object".to_string());
    };

    let description = map
        .remove("description")
        .and_then(|value| value.as_str().map(str::to_string));

    for (key, builder) in [
        ("anyOf", JsonSchema::any_of as fn(Vec<JsonSchema>, Option<String>) -> JsonSchema),
        ("oneOf", JsonSchema::one_of),
        ("allOf", JsonSchema::all_of),
    ] {
        if let Some(variants) = map.remove(key) {
            return Ok(builder(parse_schema_variants(key, variants)?, description));
        }
    }

    let schema_type = map
        .remove("type")
        .and_then(|value| value.as_str().map(str::to_string))
        .ok_or_else(|| "missing JSON schema type".to_string())?;

    match schema_type.as_str() {
        "boolean" => Ok(JsonSchema::Boolean { description }),
        "null" => Ok(JsonSchema::Null { description }),
        "string" => {
            let allowed_values = match map.remove("enum") {
                Some(JsonValue::Array(values)) => Some(
                    values
                        .into_iter()
                        .map(|value| {
                            value
                                .as_str()
                                .map(str::to_string)
                                .ok_or_else(|| "string enum values must be strings".to_string())
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                ),
                Some(_) => return Err("string enum must be an array".to_string()),
                None => None,
            };
            Ok(JsonSchema::String {
                description,
                allowed_values,
            })
        }
        "number" | "integer" => Ok(JsonSchema::Number { description }),
        "array" => {
            let items = map
                .remove("items")
                .ok_or_else(|| "array schema missing items".to_string())
                .and_then(parse_json_schema_value)?;
            Ok(JsonSchema::Array {
                items: Box::new(items),
                description,
            })
        }
        "object" => {
            let properties = match map.remove("properties") {
                Some(JsonValue::Object(properties)) => properties
                    .into_iter()
                    .map(|(key, value)| parse_json_schema_value(value).map(|schema| (key, schema)))
                    .collect::<Result<BTreeMap<_, _>, _>>()?,
                Some(_) => return Err("object schema properties must be an object".to_string()),
                None => BTreeMap::new(),
            };
            let required = match map.remove("required") {
                Some(JsonValue::Array(values)) => Some(
                    values
                        .into_iter()
                        .map(|value| {
                            value
                                .as_str()
                                .map(str::to_string)
                                .ok_or_else(|| "required entries must be strings".to_string())
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                ),
                Some(_) => return Err("object schema required must be an array".to_string()),
                None => None,
            };
            let additional_properties = map
                .remove("additionalProperties")
                .map(serde_json::from_value::<AdditionalProperties>)
                .transpose()
                .map_err(|err| err.to_string())?;
            Ok(JsonSchema::Object {
                properties,
                required,
                additional_properties,
            })
        }
        other => Err(format!("unsupported JSON schema type {other:?}")),
    }
}

fn parse_schema_variants(key: &str, value: JsonValue) -> Result<Vec<JsonSchema>, String> {
    let JsonValue::Array(values) = value else {
        return Err(format!("{key} must be an array"));
    };
    values
        .into_iter()
        .map(parse_json_schema_value)
        .collect::<Result<Vec<_>, _>>()
}

impl JsonSchema {
    fn any_of(variants: Vec<JsonSchema>, description: Option<String>) -> Self {
        Self::AnyOf {
            variants,
            description,
        }
    }

    fn one_of(variants: Vec<JsonSchema>, description: Option<String>) -> Self {
        Self::OneOf {
            variants,
            description,
        }
    }

    fn all_of(variants: Vec<JsonSchema>, description: Option<String>) -> Self {
        Self::AllOf {
            variants,
            description,
        }
    }
}

impl Serialize for JsonSchema {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            JsonSchema::Boolean { description } => {
                let mut state = serializer.serialize_struct("JsonSchema", if description.is_some() { 2 } else { 1 })?;
                state.serialize_field("type", "boolean")?;
                if let Some(desc) = description {
                    state.serialize_field("description", desc)?;
                }
                state.end()
            }
            JsonSchema::String {
                description,
                allowed_values,
            } => {
                let mut fields = 1;
                if description.is_some() {
                    fields += 1;
                }
                if allowed_values.is_some() {
                    fields += 1;
                }
                let mut state = serializer.serialize_struct("JsonSchema", fields)?;
                state.serialize_field("type", "string")?;
                if let Some(desc) = description {
                    state.serialize_field("description", desc)?;
                }
                if let Some(values) = allowed_values {
                    state.serialize_field("enum", values)?;
                }
                state.end()
            }
            JsonSchema::Null { description } => {
                let mut state = serializer.serialize_struct("JsonSchema", if description.is_some() { 2 } else { 1 })?;
                state.serialize_field("type", "null")?;
                if let Some(desc) = description {
                    state.serialize_field("description", desc)?;
                }
                state.end()
            }
            JsonSchema::Number { description } => {
                let mut state = serializer.serialize_struct("JsonSchema", if description.is_some() { 2 } else { 1 })?;
                state.serialize_field("type", "number")?;
                if let Some(desc) = description {
                    state.serialize_field("description", desc)?;
                }
                state.end()
            }
            JsonSchema::Array { items, description } => {
                let mut fields = 2; // type + items
                if description.is_some() {
                    fields += 1;
                }
                let mut state = serializer.serialize_struct("JsonSchema", fields)?;
                state.serialize_field("type", "array")?;
                state.serialize_field("items", items)?;
                if let Some(desc) = description {
                    state.serialize_field("description", desc)?;
                }
                state.end()
            }
            JsonSchema::Object {
                properties,
                required,
                additional_properties,
            } => {
                let req: Vec<String> = match required {
                    Some(explicit) => explicit.clone(),
                    None => properties.keys().cloned().collect(),
                };
                let mut fields = 3; // type, properties, required
                if additional_properties.is_some() {
                    fields += 1;
                }
                let mut state = serializer.serialize_struct("JsonSchema", fields)?;
                state.serialize_field("type", "object")?;
                state.serialize_field("properties", properties)?;
                state.serialize_field("required", &req)?;
                if let Some(additional) = additional_properties {
                    state.serialize_field("additionalProperties", additional)?;
                }
                state.end()
            }
            JsonSchema::AnyOf {
                variants,
                description,
            } => {
                let mut state = serializer.serialize_struct("JsonSchema", if description.is_some() { 2 } else { 1 })?;
                state.serialize_field("anyOf", variants)?;
                if let Some(desc) = description {
                    state.serialize_field("description", desc)?;
                }
                state.end()
            }
            JsonSchema::OneOf {
                variants,
                description,
            } => {
                let mut state = serializer.serialize_struct("JsonSchema", if description.is_some() { 2 } else { 1 })?;
                state.serialize_field("oneOf", variants)?;
                if let Some(desc) = description {
                    state.serialize_field("description", desc)?;
                }
                state.end()
            }
            JsonSchema::AllOf {
                variants,
                description,
            } => {
                let mut state = serializer.serialize_struct("JsonSchema", if description.is_some() { 2 } else { 1 })?;
                state.serialize_field("allOf", variants)?;
                if let Some(desc) = description {
                    state.serialize_field("description", desc)?;
                }
                state.end()
            }
        }
    }
}

fn create_shell_tool() -> OpenAiTool {
    let mut properties = BTreeMap::new();
    properties.insert(
        "command".to_string(),
        JsonSchema::Array {
            items: Box::new(JsonSchema::String {
                description: None,
                allowed_values: None,
            }),
            description: Some("The command to execute".to_string()),
        },
    );
    properties.insert(
        "workdir".to_string(),
        JsonSchema::String {
            description: Some("The working directory to execute the command in".to_string()),
            allowed_values: None,
        },
    );
    properties.insert(
        "timeout".to_string(),
        JsonSchema::Number {
            description: Some("Optional hard timeout in milliseconds (minimum 1,800,000 / 30 minutes). By default, commands have no hard timeout; long runs are streamed and may be backgrounded by the agent.".to_string()),
        },
    );
    properties.insert(
        "prefix_rule".to_string(),
        JsonSchema::Array {
            items: Box::new(JsonSchema::String {
                description: None,
                allowed_values: None,
            }),
            description: Some(
                "Suggests a command prefix to persist for future sessions".to_string(),
            ),
        },
    );

    OpenAiTool::Function(ResponsesApiTool {
        name: "shell".to_string(),
        description: "Runs a shell command and returns its output. Output streams live to the UI. Long-running commands may be backgrounded after an initial window. Use `wait` to await background tasks. Optional `timeout` can set a hard kill if needed.".to_string(),
        strict: false,
        parameters: JsonSchema::Object {
            properties,
            required: Some(vec!["command".to_string()]),
            additional_properties: Some(false.into()),
        },
    })
}

fn create_shell_command_tool(sandbox_policy: &SandboxPolicy) -> OpenAiTool {
    let mut properties = BTreeMap::new();
    properties.insert(
        "command".to_string(),
        JsonSchema::String {
            description: Some("The shell script to execute in the user's default shell".to_string()),
            allowed_values: None,
        },
    );
    properties.insert(
        "workdir".to_string(),
        JsonSchema::String {
            description: Some("The working directory to execute the command in".to_string()),
            allowed_values: None,
        },
    );
    properties.insert(
        "timeout_ms".to_string(),
        JsonSchema::Number {
            description: Some("The timeout for the command in milliseconds".to_string()),
        },
    );
    properties.insert(
        "login".to_string(),
        JsonSchema::Boolean {
            description: Some("Whether to run the shell with login shell semantics".to_string()),
        },
    );
    properties.insert(
        "prefix_rule".to_string(),
        JsonSchema::Array {
            items: Box::new(JsonSchema::String {
                description: None,
                allowed_values: None,
            }),
            description: Some("Suggests a command prefix to persist for future sessions".to_string()),
        },
    );

    if matches!(sandbox_policy, SandboxPolicy::WorkspaceWrite { .. }) {
        properties.insert(
            "sandbox_permissions".to_string(),
            JsonSchema::String {
                description: Some(
                    "Sandbox permissions for the command. Use \"with_additional_permissions\" to request additional sandboxed filesystem, network, or macOS permissions (preferred), or \"require_escalated\" to request running without sandbox restrictions; defaults to \"use_default\"."
                        .to_string(),
                ),
                allowed_values: Some(vec![
                    "use_default".to_string(),
                    "with_additional_permissions".to_string(),
                    "require_escalated".to_string(),
                ]),
            },
        );
        properties.insert(
            "justification".to_string(),
            JsonSchema::String {
                description: Some(
                    "Only set if sandbox_permissions is \"require_escalated\". 1-sentence explanation of why we want to run this command."
                        .to_string(),
                ),
                allowed_values: None,
            },
        );
        properties.insert(
            "additional_permissions".to_string(),
            create_additional_permissions_schema(),
        );
    }

    let description = match sandbox_policy {
        SandboxPolicy::WorkspaceWrite {
            writable_roots,
            network_access,
            ..
        } => {
            let mut description =
                "Runs a shell command and returns its output. Long-running commands may be backgrounded after an initial window. Use `wait` to await background tasks.".to_string();
            if !writable_roots.is_empty() {
                description.push_str("\n\nWritable roots:\n");
                for root in writable_roots {
                    description.push_str(&format!("- {}\n", root.display()));
                }
            }
            if !network_access {
                description.push_str(
                    "\nCommands that require network access should request additional permissions.",
                );
            }
            description
        }
        SandboxPolicy::ReadOnly | SandboxPolicy::DangerFullAccess => {
            "Runs a shell command and returns its output. Long-running commands may be backgrounded after an initial window. Use `wait` to await background tasks.".to_string()
        }
    };

    OpenAiTool::Function(ResponsesApiTool {
        name: "shell_command".to_string(),
        description,
        strict: false,
        parameters: JsonSchema::Object {
            properties,
            required: Some(vec!["command".to_string()]),
            additional_properties: Some(false.into()),
        },
    })
}

fn create_image_view_tool() -> OpenAiTool {
    let mut properties = BTreeMap::new();
    properties.insert(
        "path".to_string(),
        JsonSchema::String {
            description: Some("Local filesystem path to an image file.".to_string()),
            allowed_values: None,
        },
    );
    properties.insert(
        "alt_text".to_string(),
        JsonSchema::String {
            description: Some("Optional label for the image.".to_string()),
            allowed_values: None,
        },
    );

    OpenAiTool::Function(ResponsesApiTool {
        name: "image_view".to_string(),
        description: "Attach a local image so the model can view it.".to_string(),
        strict: false,
        parameters: JsonSchema::Object {
            properties,
            required: Some(vec!["path".to_string()]),
            additional_properties: Some(false.into()),
        },
    })
}

fn create_request_user_input_tool() -> OpenAiTool {
    let mut option_props = BTreeMap::new();
    option_props.insert(
        "label".to_string(),
        JsonSchema::String {
            description: Some("User-facing label (1-5 words).".to_string()),
            allowed_values: None,
        },
    );
    option_props.insert(
        "description".to_string(),
        JsonSchema::String {
            description: Some(
                "One short sentence explaining impact/tradeoff if selected.".to_string(),
            ),
            allowed_values: None,
        },
    );

    let options_schema = JsonSchema::Array {
        description: Some(
            "Provide 2-3 mutually exclusive choices. Put the recommended option first and suffix its label with \"(Recommended)\". Do not include an \"Other\" option in this list; the client will add a free-form \"Other\" option automatically.".to_string(),
        ),
        items: Box::new(JsonSchema::Object {
            properties: option_props,
            required: Some(vec!["label".to_string(), "description".to_string()]),
            additional_properties: Some(false.into()),
        }),
    };

    let mut question_props = BTreeMap::new();
    question_props.insert(
        "id".to_string(),
        JsonSchema::String {
            description: Some("Stable identifier for mapping answers (snake_case).".to_string()),
            allowed_values: None,
        },
    );
    question_props.insert(
        "header".to_string(),
        JsonSchema::String {
            description: Some("Short header label shown in the UI (12 or fewer chars).".to_string()),
            allowed_values: None,
        },
    );
    question_props.insert(
        "question".to_string(),
        JsonSchema::String {
            description: Some("Single-sentence prompt shown to the user.".to_string()),
            allowed_values: None,
        },
    );
    question_props.insert("options".to_string(), options_schema);

    let questions_schema = JsonSchema::Array {
        description: Some("Questions to show the user. Prefer 1 and do not exceed 3".to_string()),
        items: Box::new(JsonSchema::Object {
            properties: question_props,
            required: Some(vec![
                "id".to_string(),
                "header".to_string(),
                "question".to_string(),
                "options".to_string(),
            ]),
            additional_properties: Some(false.into()),
        }),
    };

    let mut properties = BTreeMap::new();
    properties.insert("questions".to_string(), questions_schema);

    OpenAiTool::Function(ResponsesApiTool {
        name: "request_user_input".to_string(),
        description: "Request user input for one to three short questions and wait for the response."
            .to_string(),
        strict: false,
        parameters: JsonSchema::Object {
            properties,
            required: Some(vec!["questions".to_string()]),
            additional_properties: Some(false.into()),
        },
    })
}

fn create_search_tool_bm25_tool() -> OpenAiTool {
    let mut properties = BTreeMap::new();
    properties.insert(
        "query".to_string(),
        JsonSchema::String {
            description: Some("Search query for MCP tools.".to_string()),
            allowed_values: None,
        },
    );
    properties.insert(
        "limit".to_string(),
        JsonSchema::Number {
            description: Some(
                "Maximum number of tools to return (defaults to 8).".to_string(),
            ),
        },
    );

    OpenAiTool::ToolSearch {
        execution: "client".to_string(),
        description: "Searches MCP tool metadata with BM25 and exposes matching tools for the current session/thread."
            .to_string(),
        parameters: JsonSchema::Object {
            properties,
            required: Some(vec!["query".to_string()]),
            additional_properties: Some(false.into()),
        },
    }
}

fn create_shell_tool_for_sandbox(sandbox_policy: &SandboxPolicy) -> OpenAiTool {
    let mut properties = BTreeMap::new();
    properties.insert(
        "command".to_string(),
        JsonSchema::Array {
            items: Box::new(JsonSchema::String {
                description: None,
                allowed_values: None,
            }),
            description: Some("The command to execute".to_string()),
        },
    );
    properties.insert(
        "prefix_rule".to_string(),
        JsonSchema::Array {
            items: Box::new(JsonSchema::String {
                description: None,
                allowed_values: None,
            }),
            description: Some("Suggests a command prefix to persist for future sessions".to_string()),
        },
    );
    properties.insert(
        "workdir".to_string(),
        JsonSchema::String {
            description: Some("The working directory to execute the command in".to_string()),
            allowed_values: None,
        },
    );
    properties.insert(
        "timeout_ms".to_string(),
        JsonSchema::Number {
            description: Some("Optional hard timeout in milliseconds (minimum 1,800,000 / 30 minutes). By default, commands have no hard timeout; long runs are streamed and may be backgrounded by the agent.".to_string()),
        },
    );

    if matches!(sandbox_policy, SandboxPolicy::WorkspaceWrite { .. }) {
        properties.insert(
            "sandbox_permissions".to_string(),
            JsonSchema::String {
                description: Some(
                    "Sandbox permissions for the command. Use \"with_additional_permissions\" to request additional sandboxed filesystem, network, or macOS permissions (preferred), or \"require_escalated\" to request running without sandbox restrictions; defaults to \"use_default\"."
                        .to_string(),
                ),
                allowed_values: Some(vec![
                    "use_default".to_string(),
                    "with_additional_permissions".to_string(),
                    "require_escalated".to_string(),
                ]),
            },
        );
        properties.insert(
            "justification".to_string(),
            JsonSchema::String {
                description: Some(
                    "Only set if sandbox_permissions is \"require_escalated\". 1-sentence explanation of why we want to run this command."
                        .to_string(),
                ),
                allowed_values: None,
            },
        );
        properties.insert(
            "additional_permissions".to_string(),
            create_additional_permissions_schema(),
        );
    }

    let description = match sandbox_policy {
        SandboxPolicy::WorkspaceWrite {
            network_access,
            writable_roots,
            ..
        } => {
            let roots_str = if writable_roots.is_empty() {
                "    - (none)\n".to_string()
            } else {
                writable_roots
                    .iter()
                    .map(|p| format!("    - {}\n", p.display()))
                    .collect()
            };
            format!(
                r#"
The shell tool is used to execute shell commands.
- When invoking the shell tool, your call will be running in a sandbox, and some shell commands will require escalated privileges:
  - Types of actions that require escalated privileges:
    - Writing files other than those in the writable roots
      - writable roots:
{}{}
  - Examples of commands that require escalated privileges:
    - git commit
    - npm install or pnpm install
    - cargo build
    - cargo test
- When invoking a command that will require escalated privileges:
  - Provide the sandbox_permissions parameter with the value \"require_escalated\"
  - Include a short, 1 sentence explanation for why we need escalated permissions in the justification parameter.
- When additional sandboxed filesystem access is enough:
  - Provide the sandbox_permissions parameter with the value \"with_additional_permissions\"
  - Provide additional_permissions with the minimal sandbox expansion needed.
  - Supported fields are additional_permissions.network.enabled, additional_permissions.file_system.read, additional_permissions.file_system.write, additional_permissions.macos.preferences, additional_permissions.macos.automations, additional_permissions.macos.accessibility, and additional_permissions.macos.calendar.

Long-running commands may be backgrounded after an initial window. Use `wait` to await background tasks. Optional `timeout` can set a hard kill if needed."#,
                roots_str,
                if !network_access {
                    "\n    - Commands that require network access\n"
                } else {
                    ""
                }
            )
        }
        SandboxPolicy::DangerFullAccess => {
            "Runs a shell command and returns its output. Output streams live to the UI. Long-running commands may be backgrounded after an initial window. Use `wait` to await background tasks.".to_string()
        }
        SandboxPolicy::ReadOnly => {
            "Runs a shell command and returns its output. Output streams live to the UI. Long-running commands may be backgrounded after an initial window. Use `wait` to await background tasks.".to_string()
        }
    };

    OpenAiTool::Function(ResponsesApiTool {
        name: "shell".to_string(),
        description,
        strict: false,
        parameters: JsonSchema::Object {
            properties,
            required: Some(vec!["command".to_string()]),
            additional_properties: Some(false.into()),
        },
    })
}

/// Returns JSON values that are compatible with Function Calling in the
/// Responses API:
/// https://platform.openai.com/docs/guides/function-calling?api-mode=responses
pub fn create_tools_json_for_responses_api(
    tools: &[OpenAiTool],
) -> crate::error::Result<Vec<serde_json::Value>> {
    let mut tools_json = Vec::new();

    for tool in tools {
        let json = serde_json::to_value(tool)?;
        tools_json.push(json);
    }

    Ok(tools_json)
}

pub fn create_tools_json_for_responses_lite(
    tools: &[OpenAiTool],
) -> crate::error::Result<Vec<serde_json::Value>> {
    let mut functions = ResponsesApiNamespace {
        name: DEFAULT_FUNCTION_NAMESPACE.to_string(),
        description: default_namespace_description(DEFAULT_FUNCTION_NAMESPACE),
        tools: Vec::new(),
    };
    let mut functions_index = None;
    let mut tools_json = Vec::new();

    for tool in tools {
        match tool {
            OpenAiTool::Function(tool) => {
                functions
                    .tools
                    .push(ResponsesApiNamespaceTool::Function(tool.clone()));
            }
            OpenAiTool::Freeform(tool) => {
                functions
                    .tools
                    .push(ResponsesApiNamespaceTool::Custom(tool.clone()));
            }
            OpenAiTool::Namespace(namespace) if namespace.name == DEFAULT_FUNCTION_NAMESPACE => {
                if !namespace.description.trim().is_empty() {
                    functions.description = namespace.description.clone();
                }
                functions.tools.extend(namespace.tools.clone());
            }
            tool => {
                tools_json.push(serde_json::to_value(tool)?);
                continue;
            }
        }
        functions_index.get_or_insert(tools_json.len());
    }

    if let Some(functions_index) = functions_index
        && !functions.tools.is_empty()
    {
        tools_json.insert(
            functions_index,
            serde_json::to_value(OpenAiTool::Namespace(functions))?,
        );
    }

    Ok(tools_json)
}

/// Returns JSON values that are compatible with Function Calling in the
/// Chat Completions API:
/// https://platform.openai.com/docs/guides/function-calling?api-mode=chat
pub(crate) fn create_tools_json_for_chat_completions_api(
    tools: &[OpenAiTool],
) -> crate::error::Result<Vec<serde_json::Value>> {
    // We start with the JSON for the Responses API and than rewrite it to match
    // the chat completions tool call format.
    let responses_api_tools_json = create_tools_json_for_responses_api(tools)?;
    let tools_json = responses_api_tools_json
        .into_iter()
        .filter_map(|mut tool| {
            if tool.get("type") != Some(&serde_json::Value::String("function".to_string())) {
                return None;
            }

            if let Some(map) = tool.as_object_mut() {
                // Remove "type" field as it is not needed in chat completions.
                map.remove("type");
                Some(json!({
                    "type": "function",
                    "function": map,
                }))
            } else {
                None
            }
        })
        .collect::<Vec<serde_json::Value>>();
    Ok(tools_json)
}

pub(crate) fn mcp_tool_to_openai_tool(
    fully_qualified_name: String,
    tool: mcp_types::Tool,
) -> Result<ResponsesApiTool, serde_json::Error> {
    let mcp_types::Tool {
        description,
        mut input_schema,
        ..
    } = tool;

    // OpenAI models mandate the "properties" field in the schema. The Agents
    // SDK fixed this by inserting an empty object for "properties" if it is not
    // already present https://github.com/openai/openai-agents-python/issues/449
    // so here we do the same.
    if input_schema.properties.is_none() {
        input_schema.properties = Some(serde_json::Value::Object(serde_json::Map::new()));
    }

    // Serialize to a raw JSON value so we can sanitize schemas coming from MCP
    // servers. Some servers omit the top-level or nested `type` in JSON
    // Schemas (e.g. using enum/anyOf), or use unsupported variants like
    // `integer`. Our internal JsonSchema is a small subset and requires
    // `type`, so we coerce/sanitize here for compatibility.
    let mut serialized_input_schema = serde_json::to_value(input_schema)?;
    sanitize_json_schema(&mut serialized_input_schema);
    let input_schema = serde_json::from_value::<JsonSchema>(serialized_input_schema)?;

    Ok(ResponsesApiTool {
        name: fully_qualified_name,
        description: description.unwrap_or_default(),
        strict: false,
        parameters: input_schema,
    })
}

fn dynamic_function_to_responses_tool(
    tool: &DynamicToolFunctionSpec,
) -> Result<ResponsesApiTool, serde_json::Error> {
    let input_schema = parse_tool_input_schema(&tool.input_schema)?;
    Ok(ResponsesApiTool {
        name: tool.name.clone(),
        description: tool.description.clone(),
        strict: false,
        parameters: input_schema,
    })
}

fn dynamic_namespace_to_openai_tool(
    namespace: &DynamicToolNamespaceSpec,
) -> Result<OpenAiTool, serde_json::Error> {
    let tools = namespace
        .tools
        .iter()
        .map(|tool| match tool {
            DynamicToolNamespaceTool::Function(tool) => dynamic_function_to_responses_tool(tool)
                .map(ResponsesApiNamespaceTool::Function),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let description = if namespace.description.trim().is_empty() {
        default_namespace_description(&namespace.name)
    } else {
        namespace.description.clone()
    };
    Ok(OpenAiTool::Namespace(ResponsesApiNamespace {
        name: namespace.name.clone(),
        description,
        tools,
    }))
}

fn dynamic_tool_to_openai_tool(tool: &DynamicToolSpec) -> Result<OpenAiTool, serde_json::Error> {
    match tool {
        DynamicToolSpec::Function(function) => {
            dynamic_function_to_responses_tool(function).map(OpenAiTool::Function)
        }
        DynamicToolSpec::Namespace(namespace) => dynamic_namespace_to_openai_tool(namespace),
    }
}

fn push_openai_tool_coalescing_namespaces(tools: &mut Vec<OpenAiTool>, tool: OpenAiTool) {
    match tool {
        OpenAiTool::Namespace(mut namespace) => {
            if let Some(existing_namespace) = tools.iter_mut().find_map(|tool| match tool {
                OpenAiTool::Namespace(existing_namespace)
                    if existing_namespace.name == namespace.name =>
                {
                    Some(existing_namespace)
                }
                _ => None,
            }) {
                existing_namespace.tools.append(&mut namespace.tools);
            } else {
                tools.push(OpenAiTool::Namespace(namespace));
            }
        }
        other => tools.push(other),
    }
}

fn parse_tool_input_schema(input_schema: &JsonValue) -> Result<JsonSchema, serde_json::Error> {
    let mut input_schema = input_schema.clone();
    sanitize_json_schema(&mut input_schema);
    serde_json::from_value::<JsonSchema>(input_schema)
}

/// Sanitize a JSON Schema (as serde_json::Value) so it can fit our limited
/// JsonSchema enum. This function:
/// - Ensures every schema object has a "type". If missing, infers it from
///   common keywords (properties => object, items => array, enum/const/format => string)
///   and otherwise defaults to "string".
/// - Fills required child fields (e.g. array items, object properties) with
///   permissive defaults when absent.
fn sanitize_json_schema(value: &mut JsonValue) {
    match value {
        JsonValue::Bool(_) => {
            // JSON Schema boolean form: true/false. Coerce to an accept-all string.
            *value = json!({ "type": "string" });
        }
        JsonValue::Array(arr) => {
            for v in arr.iter_mut() {
                sanitize_json_schema(v);
            }
        }
        JsonValue::Object(map) => {
            // First, recursively sanitize known nested schema holders
            if let Some(props) = map.get_mut("properties") {
                if let Some(props_map) = props.as_object_mut() {
                    for (_k, v) in props_map.iter_mut() {
                        sanitize_json_schema(v);
                    }
                }
            }
            if let Some(items) = map.get_mut("items") {
                sanitize_json_schema(items);
            }
            // Some schemas use oneOf/anyOf/allOf - sanitize their entries
            for combiner in ["oneOf", "anyOf", "allOf", "prefixItems"] {
                if let Some(v) = map.get_mut(combiner) {
                    sanitize_json_schema(v);
                }
            }

            // Normalize/ensure type
            let mut ty = map.get("type").and_then(|v| v.as_str()).map(str::to_string);

            // If type is an array (union), pick first supported; else leave to inference
            if ty.is_none() {
                if let Some(JsonValue::Array(types)) = map.get("type") {
                    for t in types {
                        if let Some(tt) = t.as_str() {
                            if matches!(
                                tt,
                                "object" | "array" | "string" | "number" | "integer" | "boolean"
                            ) {
                                ty = Some(tt.to_string());
                                break;
                            }
                        }
                    }
                }
            }

            if ty.is_none() && ["oneOf", "anyOf", "allOf"].iter().any(|key| map.contains_key(*key)) {
                return;
            }

            // Infer type if still missing
            if ty.is_none() {
                if map.contains_key("properties")
                    || map.contains_key("required")
                    || map.contains_key("additionalProperties")
                {
                    ty = Some("object".to_string());
                } else if map.contains_key("items") || map.contains_key("prefixItems") {
                    ty = Some("array".to_string());
                } else if map.contains_key("enum")
                    || map.contains_key("const")
                    || map.contains_key("format")
                {
                    ty = Some("string".to_string());
                } else if map.contains_key("minimum")
                    || map.contains_key("maximum")
                    || map.contains_key("exclusiveMinimum")
                    || map.contains_key("exclusiveMaximum")
                    || map.contains_key("multipleOf")
                {
                    ty = Some("number".to_string());
                }
            }
            // If we still couldn't infer, default to string
            let ty = ty.unwrap_or_else(|| "string".to_string());
            map.insert("type".to_string(), JsonValue::String(ty.to_string()));

            // Ensure object schemas have properties map
            if ty == "object" {
                if !map.contains_key("properties") {
                    map.insert(
                        "properties".to_string(),
                        JsonValue::Object(serde_json::Map::new()),
                    );
                }
                // If additionalProperties is an object schema, sanitize it too.
                // Leave booleans as-is, since JSON Schema allows boolean here.
                if let Some(ap) = map.get_mut("additionalProperties") {
                    let is_bool = matches!(ap, JsonValue::Bool(_));
                    if !is_bool {
                        sanitize_json_schema(ap);
                    }
                }
            }

            // Ensure array schemas have items
            if ty == "array" && !map.contains_key("items") {
                map.insert("items".to_string(), json!({ "type": "string" }));
            }
        }
        _ => {}
    }
}

/// Returns a list of OpenAiTools based on the provided config and MCP tools.
/// Note that the keys of mcp_tools should be fully qualified names. See
/// [`McpConnectionManager`] for more details.
pub fn get_openai_tools(
    config: &ToolsConfig,
    mcp_tools: Option<HashMap<String, mcp_types::Tool>>,
    browser_enabled: bool,
    _agents_active: bool,
    dynamic_tools: &[DynamicToolSpec],
) -> Vec<OpenAiTool> {
    const WEB_SEARCH_CONTENT_TYPES: [&str; 2] = ["text", "image"];

    let mut tools: Vec<OpenAiTool> = Vec::new();

    match &config.shell_type {
        ConfigShellToolType::DefaultShell => {
            tools.push(create_shell_tool());
        }
        ConfigShellToolType::ShellWithRequest { sandbox_policy } => {
            tools.push(create_shell_tool_for_sandbox(sandbox_policy));
        }
        ConfigShellToolType::ShellCommand { sandbox_policy } => {
            tools.push(create_shell_command_tool(sandbox_policy));
        }
        ConfigShellToolType::LocalShell => {
            tools.push(OpenAiTool::LocalShell {});
        }
        ConfigShellToolType::StreamableShell => {
            tools.push(OpenAiTool::Function(
                crate::exec_command::create_exec_command_tool_for_responses_api(),
            ));
            tools.push(OpenAiTool::Function(
                crate::exec_command::create_write_stdin_tool_for_responses_api(),
            ));
        }
    }

    if config.include_view_image_tool {
        tools.push(create_image_view_tool());
    }

    if let Some(apply_patch_tool_type) = &config.apply_patch_tool_type {
        let apply_patch_tool = match apply_patch_tool_type {
            ApplyPatchToolType::Function => create_apply_patch_json_tool(),
            ApplyPatchToolType::Freeform => create_apply_patch_freeform_tool(),
        };
        tools.push(apply_patch_tool);
    }

    if config.plan_tool {
        tools.push(PLAN_TOOL.clone());
    }

    tools.push(create_request_user_input_tool());
    if config.search_tool {
        tools.push(create_search_tool_bm25_tool());
    }

    tools.push(create_browser_tool(browser_enabled));

    // Add agent management tool for launching and monitoring asynchronous agents
    tools.push(create_agent_tool(config.agent_models()));

    // Add general wait tool for background completions
    tools.push(create_wait_tool());
    tools.push(create_kill_tool());
    tools.push(create_gh_run_wait_tool());
    tools.push(create_bridge_tool());

    if config.web_search_request {
        let external_web_access = Some(config.web_search_external || config.web_search_indexed);
        let indexed_web_access = config.web_search_indexed.then_some(true);
        let search_content_types = match config.web_search_tool_type {
            WebSearchToolType::Text => None,
            WebSearchToolType::TextAndImage => Some(
                WEB_SEARCH_CONTENT_TYPES
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
            ),
        };
        let tool = match &config.web_search_allowed_domains {
            Some(domains) if !domains.is_empty() => OpenAiTool::WebSearch(WebSearchTool {
                external_web_access,
                indexed_web_access,
                search_content_types,
                filters: Some(WebSearchFilters {
                    allowed_domains: Some(domains.clone()),
                }),
                user_location: None,
                search_context_size: None,
            }),
            _ => OpenAiTool::WebSearch(WebSearchTool {
                external_web_access,
                indexed_web_access,
                search_content_types,
                ..WebSearchTool::default()
            }),
        };
        tools.push(tool);
    }

    if config.image_gen_tool {
        tools.push(OpenAiTool::ImageGeneration {
            output_format: "png".to_string(),
        });
    }


    if let Some(mcp_tools) = mcp_tools {
        // Ensure deterministic ordering to maximize prompt cache hits.
        // HashMap iteration order is non-deterministic, so sort by fully-qualified tool name.
        let mut entries: Vec<(String, mcp_types::Tool)> = mcp_tools.into_iter().collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));

        for (name, tool) in entries.into_iter() {
            match mcp_tool_to_openai_tool(name.clone(), tool.clone()) {
                Ok(converted_tool) => tools.push(OpenAiTool::Function(converted_tool)),
                Err(e) => {
                    tracing::error!("Failed to convert {name:?} MCP tool to OpenAI tool: {e:?}");
                }
            }
        }
    }

    if !dynamic_tools.is_empty() {
        for tool in dynamic_tools {
            match dynamic_tool_to_openai_tool(tool) {
                Ok(converted_tool) => {
                    push_openai_tool_coalescing_namespaces(&mut tools, converted_tool)
                }
                Err(e) => {
                    tracing::error!(
                        "Failed to convert dynamic tool {:?} to OpenAI tool: {e:?}",
                        tool
                    );
                }
            }
        }
    }

    tools
}

// ——————————————————————————————————————————————————————————————
// Background waiting tool (for long-running shell calls)
// ——————————————————————————————————————————————————————————————

pub fn create_wait_tool() -> OpenAiTool {
    let mut properties = BTreeMap::new();
    properties.insert(
        "call_id".to_string(),
        JsonSchema::String {
            description: Some("Background call_id to wait for.".to_string()),
            allowed_values: None,
        },
    );
    properties.insert(
        "timeout_ms".to_string(),
        JsonSchema::Number {
            description: Some(
                "Maximum time in milliseconds to wait (default 600000 = 10 minutes, max 3600000 = 60 minutes)."
                    .to_string(),
            ),
        },
    );
    OpenAiTool::Function(ResponsesApiTool {
        name: "wait".to_string(),
        description: "Wait for the background command identified by call_id to finish (optionally bounded by timeout_ms).".to_string(),
        strict: false,
        parameters: JsonSchema::Object {
            properties,
            required: Some(vec!["call_id".to_string()]),
            additional_properties: Some(false.into()),
        },
    })
}

pub fn create_kill_tool() -> OpenAiTool {
    let mut properties = BTreeMap::new();
    properties.insert(
        "call_id".to_string(),
        JsonSchema::String {
            description: Some("Background call_id to terminate.".to_string()),
            allowed_values: None,
        },
    );

    OpenAiTool::Function(ResponsesApiTool {
        name: "kill".to_string(),
        description: "Terminate a running background command by call_id.".to_string(),
        strict: false,
        parameters: JsonSchema::Object {
            properties,
            required: Some(vec!["call_id".to_string()]),
            additional_properties: Some(false.into()),
        },
    })
}

pub fn create_gh_run_wait_tool() -> OpenAiTool {
    let mut properties = BTreeMap::new();
    properties.insert(
        "run_id".to_string(),
        JsonSchema::String {
            description: Some("GitHub Actions run id to wait for.".to_string()),
            allowed_values: None,
        },
    );
    properties.insert(
        "repo".to_string(),
        JsonSchema::String {
            description: Some("Repository in OWNER/REPO form (optional).".to_string()),
            allowed_values: None,
        },
    );
    properties.insert(
        "workflow".to_string(),
        JsonSchema::String {
            description: Some(
                "Workflow name or filename (used to select latest run when run_id is omitted)."
                    .to_string(),
            ),
            allowed_values: None,
        },
    );
    properties.insert(
        "branch".to_string(),
        JsonSchema::String {
            description: Some(
                "Branch to filter when selecting latest run (default: current branch, falling back to main)."
                    .to_string(),
            ),
            allowed_values: None,
        },
    );
    properties.insert(
        "interval_seconds".to_string(),
        JsonSchema::Number {
            description: Some("Polling interval in seconds (default 8).".to_string()),
        },
    );
    OpenAiTool::Function(ResponsesApiTool {
        name: "gh_run_wait".to_string(),
        description: "Wait for a GitHub Actions run to finish, using gh run view polling. If run_id is omitted, selects the latest run for the workflow/branch; if both are omitted, selects the latest run on the current branch."
            .to_string(),
        strict: false,
        parameters: JsonSchema::Object {
            properties,
            required: None,
            additional_properties: Some(false.into()),
        },
    })
}

pub fn create_bridge_tool() -> OpenAiTool {
    let mut properties = BTreeMap::new();

    properties.insert(
        "action".to_string(),
        JsonSchema::String {
            description: Some(
                "Required: subscribe (set level + persist), screenshot (request a screenshot), javascript (run JS on the bridge client)."
                    .to_string(),
            ),
            allowed_values: Some(vec![
                "subscribe".to_string(),
                "screenshot".to_string(),
                "javascript".to_string(),
            ]),
        },
    );

    properties.insert(
        "level".to_string(),
        JsonSchema::String {
            description: Some(
                "For action=subscribe: log level to receive (errors|warn|info|trace)."
                    .to_string(),
            ),
            allowed_values: Some(vec![
                "errors".to_string(),
                "warn".to_string(),
                "info".to_string(),
                "trace".to_string(),
            ]),
        },
    );

    properties.insert(
        "code".to_string(),
        JsonSchema::String {
            description: Some("For action=javascript: JS to execute on the bridge client.".to_string()),
            allowed_values: None,
        },
    );

    OpenAiTool::Function(ResponsesApiTool {
        name: "code_bridge".to_string(),
        description:
            "Code Bridge = local Sentry-style event stream + two-way control (errors/console/pageviews/screenshots/control). Actions: subscribe (set level, persists, requests full capabilities), screenshot (ask bridges for a screenshot), javascript (send JS to execute and return result). Examples: {\"action\":\"subscribe\",\"level\":\"trace\"}, {\"action\":\"screenshot\"}, {\"action\":\"javascript\",\"code\":\"window.location.href\"}.".to_string(),
        strict: false,
        parameters: JsonSchema::Object {
            properties,
            required: Some(vec!["action".to_string()]),
            additional_properties: Some(false.into()),
        },
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use crate::model_family::find_family_for_model;
    use mcp_types::ToolInputSchema;
    use pretty_assertions::assert_eq;

    use super::*;

    use crate::agent_defaults::enabled_agent_model_specs;

    fn test_agent_models() -> Vec<String> {
        enabled_agent_model_specs()
            .into_iter()
            .map(|spec| spec.slug.to_string())
            .collect()
    }

    fn apply_default_agent_models(config: &mut ToolsConfig) {
        config.set_agent_models(test_agent_models());
    }

    fn assert_eq_tool_names(tools: &[OpenAiTool], expected_names: &[&str]) {
        let tool_names = tools
            .iter()
            .map(|tool| match tool {
                OpenAiTool::Function(ResponsesApiTool { name, .. }) => name,
                OpenAiTool::Namespace(ResponsesApiNamespace { name, .. }) => name,
                OpenAiTool::ToolSearch { .. } => "tool_search",
                OpenAiTool::LocalShell {} => "local_shell",
                OpenAiTool::ImageGeneration { .. } => "image_generation",
                OpenAiTool::WebSearch(_) => "web_search",
                OpenAiTool::Freeform(FreeformTool { name, .. }) => name,
            })
            .collect::<Vec<_>>();

        assert_eq!(
            tool_names.len(),
            expected_names.len(),
            "tool_name mismatch, {tool_names:?}, {expected_names:?}",
        );
        for (name, expected_name) in tool_names.iter().zip(expected_names.iter()) {
            assert_eq!(
                name, expected_name,
                "tool_name mismatch, {name:?}, {expected_name:?}"
            );
        }
    }

    #[test]
    fn test_get_openai_tools() {
        let model_family = find_family_for_model("codex-mini-latest")
            .expect("codex-mini-latest should be a valid model family");
        let mut config = ToolsConfig::new(
            &model_family,
            AskForApproval::Never,
            SandboxPolicy::ReadOnly,
            true,
            false,
            true,
            /*use_experimental_streamable_shell_tool*/ false,
            false,
        );
        apply_default_agent_models(&mut config);
        let tools = get_openai_tools(&config, Some(HashMap::new()), false, false, &[]);

        assert_eq_tool_names(
            &tools,
            &[
                "local_shell",
                "update_plan",
                "request_user_input",
                "browser",
                "agent",
                "wait",
                "kill",
                "gh_run_wait",
                "code_bridge",
                "web_search",
            ],
        );
    }

    #[test]
    fn test_web_search_defaults_to_external_access_enabled() {
        let model_family = find_family_for_model("o3").expect("o3 should be a valid model family");
        let mut config = ToolsConfig::new(
            &model_family,
            AskForApproval::Never,
            SandboxPolicy::ReadOnly,
            false,
            false,
            true,
            /*use_experimental_streamable_shell_tool*/ false,
            false,
        );
        apply_default_agent_models(&mut config);

        let tools = get_openai_tools(&config, Some(HashMap::new()), false, false, &[]);
        let web_search_tool = tools
            .iter()
            .find_map(|tool| match tool {
                OpenAiTool::WebSearch(web_search_tool) => Some(web_search_tool),
                _ => None,
            })
            .expect("web_search tool should be present");

        assert_eq!(web_search_tool.external_web_access, Some(true));
        assert_eq!(web_search_tool.search_content_types, None);
    }

    #[test]
    fn test_web_search_text_and_image_sets_search_content_types() {
        let mut model_family =
            find_family_for_model("o3").expect("o3 should be a valid model family");
        model_family.web_search_tool_type = WebSearchToolType::TextAndImage;
        let mut config = ToolsConfig::new(
            &model_family,
            AskForApproval::Never,
            SandboxPolicy::ReadOnly,
            false,
            false,
            true,
            /*use_experimental_streamable_shell_tool*/ false,
            false,
        );
        apply_default_agent_models(&mut config);

        let tools = get_openai_tools(&config, Some(HashMap::new()), false, false, &[]);
        let web_search_tool = tools
            .iter()
            .find_map(|tool| match tool {
                OpenAiTool::WebSearch(web_search_tool) => Some(web_search_tool),
                _ => None,
            })
            .expect("web_search tool should be present");

        assert_eq!(
            web_search_tool.search_content_types,
            Some(vec!["text".to_string(), "image".to_string()])
        );
    }

    #[test]
    fn test_image_generation_tool_is_opt_in() {
        let supported_family =
            find_family_for_model("o3").expect("o3 should be a valid model family");
        let mut supported_config = ToolsConfig::new(
            &supported_family,
            AskForApproval::Never,
            SandboxPolicy::ReadOnly,
            false,
            false,
            false,
            /*use_experimental_streamable_shell_tool*/ false,
            true,
        );
        apply_default_agent_models(&mut supported_config);
        let supported_tools =
            get_openai_tools(&supported_config, Some(HashMap::new()), false, false, &[]);
        assert!(
            !supported_tools
                .iter()
                .any(|tool| matches!(tool, OpenAiTool::ImageGeneration { .. })),
            "image_generation should be disabled by default"
        );

        supported_config.image_gen_tool = true;
        let supported_tools =
            get_openai_tools(&supported_config, Some(HashMap::new()), false, false, &[]);
        assert!(
            supported_tools
                .iter()
                .any(|tool| matches!(tool, OpenAiTool::ImageGeneration { .. })),
            "image_generation should be available when explicitly enabled"
        );
    }

    #[test]
    fn test_web_search_external_access_can_be_disabled() {
        let model_family = find_family_for_model("o3").expect("o3 should be a valid model family");
        let mut config = ToolsConfig::new(
            &model_family,
            AskForApproval::Never,
            SandboxPolicy::ReadOnly,
            false,
            false,
            true,
            /*use_experimental_streamable_shell_tool*/ false,
            false,
        );
        config.web_search_external = false;
        config.web_search_allowed_domains = Some(vec!["openai.com".to_string()]);
        apply_default_agent_models(&mut config);

        let tools = get_openai_tools(&config, Some(HashMap::new()), false, false, &[]);
        let web_search_tool = tools
            .iter()
            .find_map(|tool| match tool {
                OpenAiTool::WebSearch(web_search_tool) => Some(web_search_tool),
                _ => None,
            })
            .expect("web_search tool should be present");

        assert_eq!(web_search_tool.external_web_access, Some(false));
        assert_eq!(web_search_tool.indexed_web_access, None);
        assert_eq!(
            web_search_tool
                .filters
                .as_ref()
                .and_then(|filters| filters.allowed_domains.as_ref())
                .cloned(),
            Some(vec!["openai.com".to_string()])
        );
    }

    #[test]
    fn test_web_search_indexed_access_sets_canonical_field() {
        let model_family = find_family_for_model("o3").expect("o3 should be a valid model family");
        let mut config = ToolsConfig::new(
            &model_family,
            AskForApproval::Never,
            SandboxPolicy::ReadOnly,
            false,
            false,
            true,
            /*use_experimental_streamable_shell_tool*/ false,
            false,
        );
        config.web_search_external = false;
        config.web_search_indexed = true;
        apply_default_agent_models(&mut config);

        let tools = get_openai_tools(&config, Some(HashMap::new()), false, false, &[]);
        let web_search_tool = tools
            .iter()
            .find_map(|tool| match tool {
                OpenAiTool::WebSearch(web_search_tool) => Some(web_search_tool),
                _ => None,
            })
            .expect("web_search tool should be present");

        assert_eq!(web_search_tool.external_web_access, Some(true));
        assert_eq!(web_search_tool.indexed_web_access, Some(true));
    }

    #[test]
    fn test_get_openai_tools_with_active_agents() {
        let model_family = find_family_for_model("codex-mini-latest")
            .expect("codex-mini-latest should be a valid model family");
        let mut config = ToolsConfig::new(
            &model_family,
            AskForApproval::Never,
            SandboxPolicy::ReadOnly,
            true,
            false,
            true,
            /*use_experimental_streamable_shell_tool*/ false,
            false,
        );
        apply_default_agent_models(&mut config);
        let tools = get_openai_tools(&config, Some(HashMap::new()), false, true, &[]);

        assert_eq_tool_names(
            &tools,
            &[
                "local_shell",
                "update_plan",
                "request_user_input",
                "browser",
                "agent",
                "wait",
                "kill",
                "gh_run_wait",
                "code_bridge",
                "web_search",
            ],
        );
    }

    #[test]
    fn test_get_openai_tools_default_shell() {
        let model_family = find_family_for_model("o3").expect("o3 should be a valid model family");
        let mut config = ToolsConfig::new(
            &model_family,
            AskForApproval::Never,
            SandboxPolicy::ReadOnly,
            true,
            false,
            true,
            /*use_experimental_streamable_shell_tool*/ false,
            false,
        );
        apply_default_agent_models(&mut config);
        let tools = get_openai_tools(&config, Some(HashMap::new()), false, false, &[]);

        assert_eq_tool_names(
            &tools,
            &[
                "shell",
                "update_plan",
                "request_user_input",
                "browser",
                "agent",
                "wait",
                "kill",
                "gh_run_wait",
                "code_bridge",
                "web_search",
            ],
        );
    }

    #[test]
    fn test_get_openai_tools_shell_command_model() {
        let model_family = find_family_for_model("gpt-5.4").expect("gpt-5.4 should be a valid model family");
        let mut config = ToolsConfig::new(
            &model_family,
            AskForApproval::Never,
            SandboxPolicy::ReadOnly,
            false,
            false,
            true,
            /*use_experimental_streamable_shell_tool*/ false,
            false,
        );
        apply_default_agent_models(&mut config);
        let tools = get_openai_tools(&config, Some(HashMap::new()), false, false, &[]);

        assert_eq_tool_names(
            &tools,
            &[
                "shell_command",
                "request_user_input",
                "browser",
                "agent",
                "wait",
                "kill",
                "gh_run_wait",
                "code_bridge",
                "web_search",
            ],
        );
    }

    #[test]
    fn windows_apply_patch_keeps_shell_command_for_shell_command_models() {
        let model_family =
            find_family_for_model("gpt-5.4").expect("gpt-5.4 should be a valid model family");

        let shell_type = select_shell_type_for_platform(
            &model_family,
            &SandboxPolicy::ReadOnly,
            false,
        );

        assert!(matches!(
            shell_type,
            ConfigShellToolType::ShellCommand {
                sandbox_policy: SandboxPolicy::ReadOnly,
            }
        ));
    }

    #[test]
    fn windows_without_apply_patch_keeps_shell_command_models_unchanged() {
        let model_family =
            find_family_for_model("gpt-5.4").expect("gpt-5.4 should be a valid model family");

        let shell_type = select_shell_type_for_platform(
            &model_family,
            &SandboxPolicy::ReadOnly,
            false,
        );

        assert!(matches!(
            shell_type,
            ConfigShellToolType::ShellCommand {
                sandbox_policy: SandboxPolicy::ReadOnly,
            }
        ));
    }

    #[test]
    fn windows_apply_patch_uses_function_tool() {
        let model_family =
            find_family_for_model("gpt-5.4").expect("gpt-5.4 should be a valid model family");

        assert_eq!(
            apply_patch_tool_type_for_platform(&model_family, true, true),
            Some(ApplyPatchToolType::Function)
        );
    }

    #[test]
    fn test_get_openai_tools_mcp_tools() {
        let model_family = find_family_for_model("o3").expect("o3 should be a valid model family");
        let mut config = ToolsConfig::new(
            &model_family,
            AskForApproval::Never,
            SandboxPolicy::ReadOnly,
            false,
            false,
            true,
            /*use_experimental_streamable_shell_tool*/ false,
            false,
        );
        apply_default_agent_models(&mut config);
        let tools = get_openai_tools(
            &config,
            Some(HashMap::from([(
                "test_server/do_something_cool".to_string(),
                mcp_types::Tool {
                    name: "do_something_cool".to_string(),
                    input_schema: ToolInputSchema {
                        properties: Some(serde_json::json!({
                            "string_argument": {
                                "type": "string",
                            },
                            "number_argument": {
                                "type": "number",
                            },
                            "object_argument": {
                                "type": "object",
                                "properties": {
                                    "string_property": { "type": "string" },
                                    "number_property": { "type": "number" },
                                },
                                "required": [
                                    "string_property",
                                    "number_property",
                                ],
                                "additionalProperties": Some(false),
                            },
                        })),
                        required: None,
                        r#type: "object".to_string(),
                    },
                    output_schema: None,
                    title: None,
                    annotations: None,
                    description: Some("Do something cool".to_string()),
                },
            )])),
            false,
            true,
            &[],
        );

        assert_eq_tool_names(
            &tools,
            &[
                "shell",
                "request_user_input",
                "browser",
                "agent",
                "wait",
                "kill",
                "gh_run_wait",
                "code_bridge",
                "web_search",
                "test_server/do_something_cool",
            ],
        );

        assert_eq!(
            tools[9],
            OpenAiTool::Function(ResponsesApiTool {
                name: "test_server/do_something_cool".to_string(),
                parameters: JsonSchema::Object {
                    properties: BTreeMap::from([
                        (
                            "string_argument".to_string(),
                            JsonSchema::String { description: None, allowed_values: None }
                        ),
                        (
                            "number_argument".to_string(),
                            JsonSchema::Number { description: None }
                        ),
                        (
                            "object_argument".to_string(),
                            JsonSchema::Object {
                                properties: BTreeMap::from([
                                    (
                                        "string_property".to_string(),
                                        JsonSchema::String { description: None, allowed_values: None }
                                    ),
                                    (
                                        "number_property".to_string(),
                                        JsonSchema::Number { description: None }
                                    ),
                                ]),
                                required: Some(vec![
                                    "string_property".to_string(),
                                    "number_property".to_string(),
                                ]),
                                additional_properties: Some(false.into()),
                            },
                        ),
                    ]),
                    required: None,
                    additional_properties: None,
                },
                description: "Do something cool".to_string(),
                strict: false,
            })
        );
    }

    #[test]
    fn test_get_openai_tools_mcp_tools_with_additional_properties_schema() {
        let model_family = find_family_for_model("o3").expect("o3 should be a valid model family");
        let mut config = ToolsConfig::new_from_params(&ToolsConfigParams {
            model_family: &model_family,
            approval_policy: AskForApproval::Never,
            sandbox_policy: SandboxPolicy::ReadOnly,
            include_plan_tool: false,
            include_apply_patch_tool: false,
            include_web_search_request: true,
            use_streamable_shell_tool: false,
            include_view_image_tool: true,
        });
        apply_default_agent_models(&mut config);
        let tools = get_openai_tools(
            &config,
            Some(HashMap::from([(
                "test_server/do_something_cool".to_string(),
                mcp_types::Tool {
                    name: "do_something_cool".to_string(),
                    input_schema: ToolInputSchema {
                        properties: Some(serde_json::json!({
                            "string_argument": {
                                "type": "string",
                            },
                            "number_argument": {
                                "type": "number",
                            },
                            "object_argument": {
                                "type": "object",
                                "properties": {
                                    "string_property": { "type": "string" },
                                    "number_property": { "type": "number" },
                                },
                                "required": [
                                    "string_property",
                                    "number_property",
                                ],
                                "additionalProperties": {
                                    "type": "object",
                                    "properties": {
                                        "addtl_prop": { "type": "string" },
                                    },
                                    "required": [
                                        "addtl_prop",
                                    ],
                                    "additionalProperties": false,
                                },
                            },
                        })),
                        required: None,
                        r#type: "object".to_string(),
                    },
                    output_schema: None,
                    title: None,
                    annotations: None,
                    description: Some("Do something cool".to_string()),
                },
            )])),
            false,
            true,
            &[],
        );

        assert_eq_tool_names(
            &tools,
            &[
                "shell",
                "image_view",
                "request_user_input",
                "browser",
                "agent",
                "wait",
                "kill",
                "gh_run_wait",
                "code_bridge",
                "web_search",
                "test_server/do_something_cool",
            ],
        );

        assert_eq!(
            tools[10],
            OpenAiTool::Function(ResponsesApiTool {
                name: "test_server/do_something_cool".to_string(),
                parameters: JsonSchema::Object {
                    properties: BTreeMap::from([
                        (
                            "string_argument".to_string(),
                            JsonSchema::String { description: None, allowed_values: None }
                        ),
                        (
                            "number_argument".to_string(),
                            JsonSchema::Number { description: None }
                        ),
                        (
                            "object_argument".to_string(),
                            JsonSchema::Object {
                                properties: BTreeMap::from([
                                    (
                                        "string_property".to_string(),
                                        JsonSchema::String { description: None, allowed_values: None }
                                    ),
                                    (
                                        "number_property".to_string(),
                                        JsonSchema::Number { description: None }
                                    ),
                                ]),
                                required: Some(vec![
                                    "string_property".to_string(),
                                    "number_property".to_string(),
                                ]),
                                additional_properties: Some(
                                    JsonSchema::Object {
                                        properties: BTreeMap::from([(
                                            "addtl_prop".to_string(),
                                            JsonSchema::String { description: None, allowed_values: None }
                                        ),]),
                                        required: Some(vec!["addtl_prop".to_string(),]),
                                        additional_properties: Some(false.into()),
                                    }
                                    .into()
                                ),
                            },
                        ),
                    ]),
                    required: None,
                    additional_properties: None,
                },
                description: "Do something cool".to_string(),
                strict: false,
            })
        );
    }

    #[test]
    fn test_get_openai_tools_mcp_tools_sorted_by_name() {
        let model_family = find_family_for_model("o3").expect("o3 should be a valid model family");
        let _config = ToolsConfig::new(
            &model_family,
            AskForApproval::Never,
            SandboxPolicy::ReadOnly,
            false,
            false,
            true,
            /*use_experimental_streamable_shell_tool*/ false,
            false,
        );
    }

    #[test]
    fn test_mcp_tool_property_missing_type_defaults_to_string() {
        let model_family = find_family_for_model("o3").expect("o3 should be a valid model family");
        let mut config = ToolsConfig::new_from_params(&ToolsConfigParams {
            model_family: &model_family,
            approval_policy: AskForApproval::Never,
            sandbox_policy: SandboxPolicy::ReadOnly,
            include_plan_tool: false,
            include_apply_patch_tool: false,
            include_web_search_request: true,
            use_streamable_shell_tool: false,
            include_view_image_tool: true,
        });
        apply_default_agent_models(&mut config);

        let tools = get_openai_tools(
            &config,
            Some(HashMap::from([(
                "dash/search".to_string(),
                mcp_types::Tool {
                    name: "search".to_string(),
                    input_schema: ToolInputSchema {
                        properties: Some(serde_json::json!({
                            "query": {
                                "description": "search query"
                            }
                        })),
                        required: None,
                        r#type: "object".to_string(),
                    },
                    output_schema: None,
                    title: None,
                    annotations: None,
                    description: Some("Search docs".to_string()),
                },
            )])),
            false,
            true,
            &[],
        );

        assert_eq_tool_names(
            &tools,
            &[
                "shell",
                "image_view",
                "request_user_input",
                "browser",
                "agent",
                "wait",
                "kill",
                "gh_run_wait",
                "code_bridge",
                "web_search",
                "dash/search",
            ],
        );

        assert_eq!(
            tools[10],
            OpenAiTool::Function(ResponsesApiTool {
                name: "dash/search".to_string(),
                parameters: JsonSchema::Object {
                    properties: BTreeMap::from([(
                        "query".to_string(),
                        JsonSchema::String {
                            description: Some("search query".to_string()),
                            allowed_values: None,
                        }
                    )]),
                    required: None,
                    additional_properties: None,
                },
                description: "Search docs".to_string(),
                strict: false,
            })
        );
    }

    #[test]
    fn test_mcp_tool_integer_normalized_to_number() {
        let model_family = find_family_for_model("o3").expect("o3 should be a valid model family");
        let mut config = ToolsConfig::new(
            &model_family,
            AskForApproval::Never,
            SandboxPolicy::ReadOnly,
            false,
            false,
            true,
            /*use_experimental_streamable_shell_tool*/ false,
            false,
        );
        apply_default_agent_models(&mut config);

        let tools = get_openai_tools(
            &config,
            Some(HashMap::from([(
                "dash/paginate".to_string(),
                mcp_types::Tool {
                    name: "paginate".to_string(),
                    input_schema: ToolInputSchema {
                        properties: Some(serde_json::json!({
                            "page": { "type": "integer" }
                        })),
                        required: None,
                        r#type: "object".to_string(),
                    },
                    output_schema: None,
                    title: None,
                    annotations: None,
                    description: Some("Pagination".to_string()),
                },
            )])),
            false,
            true,
            &[],
        );

        assert_eq_tool_names(
            &tools,
            &[
                "shell",
                "request_user_input",
                "browser",
                "agent",
                "wait",
                "kill",
                "gh_run_wait",
                "code_bridge",
                "web_search",
                "dash/paginate",
            ],
        );
        let paginate_tool = tools
            .iter()
            .find(|tool| matches!(tool, OpenAiTool::Function(ResponsesApiTool { name, .. }) if name == "dash/paginate"))
            .expect("dash/paginate tool present");

        assert_eq!(
            paginate_tool,
            &OpenAiTool::Function(ResponsesApiTool {
                name: "dash/paginate".to_string(),
                parameters: JsonSchema::Object {
                    properties: BTreeMap::from([(
                        "page".to_string(),
                        JsonSchema::Number { description: None }
                    )]),
                    required: None,
                    additional_properties: None,
                },
                description: "Pagination".to_string(),
                strict: false,
            })
        );
    }

    #[test]
    fn test_mcp_tool_array_without_items_gets_default_string_items() {
        let model_family = find_family_for_model("o3").expect("o3 should be a valid model family");
        let mut config = ToolsConfig::new(
            &model_family,
            AskForApproval::Never,
            SandboxPolicy::ReadOnly,
            false,
            false,
            true,
            /*use_experimental_streamable_shell_tool*/ false,
            false,
        );
        apply_default_agent_models(&mut config);

        let tools = get_openai_tools(
            &config,
            Some(HashMap::from([(
                "dash/tags".to_string(),
                mcp_types::Tool {
                    name: "tags".to_string(),
                    input_schema: ToolInputSchema {
                        properties: Some(serde_json::json!({
                            "tags": { "type": "array" }
                        })),
                        required: None,
                        r#type: "object".to_string(),
                    },
                    output_schema: None,
                    title: None,
                    annotations: None,
                    description: Some("Tags".to_string()),
                },
            )])),
            false,
            true,
            &[],
        );

        assert_eq_tool_names(
            &tools,
            &[
                "shell",
                "request_user_input",
                "browser",
                "agent",
                "wait",
                "kill",
                "gh_run_wait",
                "code_bridge",
                "web_search",
                "dash/tags",
            ],
        );
        assert_eq!(
            tools[9],
            OpenAiTool::Function(ResponsesApiTool {
                name: "dash/tags".to_string(),
                parameters: JsonSchema::Object {
                    properties: BTreeMap::from([(
                        "tags".to_string(),
                        JsonSchema::Array {
                            items: Box::new(JsonSchema::String { description: None, allowed_values: None }),
                            description: None
                        }
                    )]),
                    required: None,
                    additional_properties: None,
                },
                description: "Tags".to_string(),
                strict: false,
            })
        );
    }

    #[test]
    fn test_mcp_tool_schema_composition_is_preserved() {
        let model_family = find_family_for_model("o3").expect("o3 should be a valid model family");
        let mut config = ToolsConfig::new(
            &model_family,
            AskForApproval::Never,
            SandboxPolicy::ReadOnly,
            false,
            false,
            true,
            /*use_experimental_streamable_shell_tool*/ false,
            false,
        );
        apply_default_agent_models(&mut config);

        for composition_key in ["anyOf", "oneOf", "allOf"] {
            let variants = serde_json::json!([
                { "type": "string" },
                { "type": "number" }
            ]);
            let mut value_schema = serde_json::Map::new();
            value_schema.insert(composition_key.to_string(), variants.clone());

            let tools = get_openai_tools(
                &config,
                Some(HashMap::from([(
                    "dash/value".to_string(),
                    mcp_types::Tool {
                        name: "value".to_string(),
                        input_schema: ToolInputSchema {
                            properties: Some(serde_json::json!({
                                "value": JsonValue::Object(value_schema.clone())
                            })),
                            required: None,
                            r#type: "object".to_string(),
                        },
                        output_schema: None,
                        title: None,
                        annotations: None,
                        description: Some("Composed Value".to_string()),
                    },
                )])),
                false,
                true,
                &[],
            );

            assert_eq_tool_names(
                &tools,
                &[
                    "shell",
                    "request_user_input",
                    "browser",
                    "agent",
                    "wait",
                    "kill",
                    "gh_run_wait",
                    "code_bridge",
                    "web_search",
                    "dash/value",
                ],
            );

            let OpenAiTool::Function(tool) = &tools[9] else {
                panic!("expected MCP tool to be a function");
            };
            let parameters = serde_json::to_value(&tool.parameters)
                .expect("tool parameters should serialize");
            assert_eq!(
                parameters["properties"]["value"],
                JsonValue::Object(value_schema)
            );
        }
    }

    #[test]
    fn test_mcp_tool_optional_field_with_null_variant_converts() {
        // The usual MCP (and pydantic/schemars) shape of an optional field.
        let optional = serde_json::json!({
            "anyOf": [
                { "type": "null" },
                { "type": "array", "items": { "type": "string" } }
            ],
            "description": "paths to read"
        });
        let tool = mcp_tool_to_openai_tool(
            "docs__get_entries".to_string(),
            mcp_types::Tool {
                name: "get_entries".to_string(),
                input_schema: ToolInputSchema {
                    properties: Some(serde_json::json!({ "paths": optional.clone() })),
                    required: None,
                    r#type: "object".to_string(),
                },
                output_schema: None,
                title: None,
                annotations: None,
                description: Some("Read entries".to_string()),
            },
        )
        .expect("a null variant must not drop the whole tool");
        let parameters = serde_json::to_value(&tool.parameters).expect("serialize");
        assert_eq!(parameters["properties"]["paths"], optional);
    }

    #[test]
    fn test_shell_tool_for_sandbox_workspace_write() {
        let sandbox_policy = SandboxPolicy::WorkspaceWrite {
            writable_roots: vec!["workspace".into()],
            network_access: false,
            exclude_tmpdir_env_var: false,
            exclude_slash_tmp: false,
            allow_git_writes: true,
        };
        let tool = super::create_shell_tool_for_sandbox(&sandbox_policy);
        let OpenAiTool::Function(ResponsesApiTool {
            description, name, ..
        }) = &tool
        else {
            panic!("expected function tool");
        };
        assert_eq!(name, "shell");
        assert!(
            description.contains("The shell tool is used to execute shell commands."),
            "description should explain shell usage"
        );
        assert!(
            description.contains("writable roots:"),
            "description should list writable roots"
        );
        assert!(
            description.contains("- workspace"),
            "description should mention workspace root"
        );
        assert!(
            description.contains("Commands that require network access"),
            "description should mention network access requirements"
        );
        assert!(
            description.contains("Long-running commands may be backgrounded"),
            "description should mention backgrounded commands"
        );
    }

    #[test]
    fn test_shell_tool_for_sandbox_readonly() {
        let tool = super::create_shell_tool_for_sandbox(&SandboxPolicy::ReadOnly);
        let OpenAiTool::Function(ResponsesApiTool {
            description, name, ..
        }) = &tool
        else {
            panic!("expected function tool");
        };
        assert_eq!(name, "shell");

        assert_eq!(name, "shell");
        assert!(description.starts_with("Runs a shell command and returns its output."));
        assert!(description.contains("Long-running commands may be backgrounded"));
    }

    #[test]
    fn test_shell_tool_for_sandbox_danger_full_access() {
        let tool = super::create_shell_tool_for_sandbox(&SandboxPolicy::DangerFullAccess);
        let OpenAiTool::Function(ResponsesApiTool {
            description, name, ..
        }) = &tool
        else {
            panic!("expected function tool");
        };
        assert_eq!(name, "shell");
        assert!(description.starts_with("Runs a shell command and returns its output."));
        assert!(description.contains("Long-running commands may be backgrounded"));
    }
}

fn create_browser_tool(browser_enabled: bool) -> OpenAiTool {
    let mut actions = vec!["open", "status", "fetch"];
    if browser_enabled {
        actions.extend([
            "close",
            "click",
            "move",
            "type",
            "key",
            "javascript",
            "scroll",
            "history",
            "inspect",
            "console",
            "cleanup",
            "cdp",
        ]);
    }

    let mut properties = BTreeMap::new();
    properties.insert(
        "action".to_string(),
        JsonSchema::String {
            description: Some(
                "Required: choose one of the supported browser actions (e.g., 'open', 'click', 'fetch')."
                    .to_string(),
            ),
            allowed_values: Some(actions.iter().map(|value| value.to_string()).collect()),
        },
    );

    properties.insert(
        "url".to_string(),
        JsonSchema::String {
            description: Some(
                "For action=open or fetch: URL to navigate to or retrieve (e.g., https://example.com)."
                    .to_string(),
            ),
            allowed_values: None,
        },
    );
    properties.insert(
        "type".to_string(),
        JsonSchema::String {
            description: Some(
                "For action=click: optional mouse event type ('click', 'mousedown', 'mouseup')."
                    .to_string(),
            ),
            allowed_values: None,
        },
    );
    properties.insert(
        "x".to_string(),
        JsonSchema::Number {
            description: Some(
                "For actions=click/move/inspect: absolute X coordinate; use with 'y'."
                    .to_string(),
            ),
        },
    );
    properties.insert(
        "y".to_string(),
        JsonSchema::Number {
            description: Some(
                "For actions=click/move/inspect: absolute Y coordinate; use with 'x'."
                    .to_string(),
            ),
        },
    );
    properties.insert(
        "dx".to_string(),
        JsonSchema::Number {
            description: Some(
                "For action=move/scroll: relative X delta in CSS pixels (use with 'dy')."
                    .to_string(),
            ),
        },
    );
    properties.insert(
        "dy".to_string(),
        JsonSchema::Number {
            description: Some(
                "For action=move/scroll: relative Y delta in CSS pixels (use with 'dx')."
                    .to_string(),
            ),
        },
    );
    properties.insert(
        "text".to_string(),
        JsonSchema::String {
            description: Some("For action=type: text to send to the focused element.".to_string()),
            allowed_values: None,
        },
    );
    properties.insert(
        "key".to_string(),
        JsonSchema::String {
            description: Some(
                "For action=key: key to press (e.g., Enter, Tab, Escape).".to_string(),
            ),
            allowed_values: None,
        },
    );
    properties.insert(
        "code".to_string(),
        JsonSchema::String {
            description: Some(
                "For action=javascript: JavaScript source to execute in the browser context.".to_string(),
            ),
            allowed_values: None,
        },
    );
    properties.insert(
        "direction".to_string(),
        JsonSchema::String {
            description: Some("For action=history: history direction ('back' or 'forward').".to_string()),
            allowed_values: None,
        },
    );
    properties.insert(
        "id".to_string(),
        JsonSchema::String {
            description: Some(
                "For action=inspect: optional element id (without '#') to inspect.".to_string(),
            ),
            allowed_values: None,
        },
    );
    properties.insert(
        "lines".to_string(),
        JsonSchema::Number {
            description: Some(
                "For action=console: optional number of recent console lines to return.".to_string(),
            ),
        },
    );
    properties.insert(
        "method".to_string(),
        JsonSchema::String {
            description: Some(
                "For action=cdp: Chrome DevTools Protocol method name (e.g., 'Page.navigate')."
                    .to_string(),
            ),
            allowed_values: None,
        },
    );
    properties.insert(
        "params".to_string(),
        JsonSchema::Object {
            properties: BTreeMap::new(),
            required: None,
            additional_properties: Some(true.into()),
        },
    );
    properties.insert(
        "target".to_string(),
        JsonSchema::String {
            description: Some("For action=cdp: target session ('page' default or 'browser').".to_string()),
            allowed_values: None,
        },
    );
    properties.insert(
        "timeout_ms".to_string(),
        JsonSchema::Number {
            description: Some(
                "For action=fetch: optional timeout in milliseconds for the HTTP request.".to_string(),
            ),
        },
    );
    properties.insert(
        "mode".to_string(),
        JsonSchema::String {
            description: Some(
                "For action=fetch: optional fetch mode ('auto', 'browser', or 'http').".to_string(),
            ),
            allowed_values: None,
        },
    );

    OpenAiTool::Function(ResponsesApiTool {
        name: "browser".to_string(),
        description: "Unified browser controller for navigation, interaction, console access, DevTools commands, and one-shot fetches. Choose an action and supply the matching fields.".to_string(),
        strict: false,
        parameters: JsonSchema::Object {
            properties,
            required: Some(vec!["action".to_string()]),
            additional_properties: Some(false.into()),
        },
    })
}
