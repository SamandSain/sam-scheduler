use crate::{Client, RequestError};
use sam_commands::{
    exchange_templates::{Catalog, ExcelTemplate, Preview, Request},
    lan::PreviewCommit,
};

#[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
#[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
impl Client {
    pub async fn excel_template(&self, spec: &str) -> Result<ExcelTemplate, String> {
        use sam_commands::exchange_templates::{Definition, Family, Scope};
        let (scope, name) = spec
.split_once(':')
.ok_or("Use shared:NAME or personal:NAME.")?;
        let scope = match scope {
            "shared" => Scope::Shared,
            "personal" => Scope::Personal,
            _ => return Err("Use shared:NAME or personal:NAME.".into()),
        };
        let catalog = self
.exchange_templates().await
.map_err(|error| error.to_string())?;
        catalog
.entries
.into_iter()
.find_map(|entry| match entry.definition {
                Definition::Excel(template)
                    if entry.key.family == Family::Excel
                        && entry.key.scope == scope
                        && entry.key.name == name =>
                {
                    Some(template)
                }
                _ => None,
            })
.ok_or_else(|| format!("Excel catalog template {spec} was not found."))
    }

    pub async fn exchange_templates(&self) -> Result<Catalog, RequestError> {
        let url = self
.origin
.join("/api/v1/exchange-templates")
.map_err(|error| {
                RequestError::new(None, None, format!("Invalid SAM server URL: {error}"))
            })?;
        self.project_response(self.send(self.http.get(url)).await?).await
    }

    pub async fn preview_exchange_template(&self, request: &Request) -> Result<Preview, RequestError> {
        self.server_post("/api/v1/exchange-templates-preview", request).await
    }

    pub async fn commit_exchange_template(
        &self,
        approval: &PreviewCommit<Request>,
) -> Result<Preview, RequestError> {
        self.server_post("/api/v1/exchange-templates", approval).await
    }
}
