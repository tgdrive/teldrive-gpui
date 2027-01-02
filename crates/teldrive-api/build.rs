use std::{collections::HashSet, env, fs, path::PathBuf};

use openapiv3::{OpenAPI, Parameter, ReferenceOr};

fn sanitize_spec(spec: &mut OpenAPI) {
    // Strip `in: cookie` parameters (and $refs to them) because `reqwest::cookie::Jar`
    // manages cookies automatically and Progenitor does not support OpenAPI `in: cookie` parameters.
    let mut removed_refs: HashSet<String> = HashSet::new();
    if let Some(components) = spec.components.as_mut() {
        components.parameters.retain(|name, p| {
            let is_cookie = matches!(p, ReferenceOr::Item(Parameter::Cookie { .. }));
            if is_cookie {
                removed_refs.insert(format!("#/components/parameters/{name}"));
            }
            !is_cookie
        });
    }

    let keep_param = |p: &ReferenceOr<Parameter>| match p {
        ReferenceOr::Item(Parameter::Cookie { .. }) => false,
        ReferenceOr::Reference { reference } => !removed_refs.contains(reference),
        _ => true,
    };

    // Progenitor expects at most one media type per response and at most one 2xx success schema.
    let collapse_media = |resp: &mut openapiv3::Response| {
        if resp.content.len() > 1 {
            if let Some(json) = resp.content.shift_remove("application/json") {
                resp.content.clear();
                resp.content.insert("application/json".to_string(), json);
            } else if let Some((k, v)) = resp.content.shift_remove_index(0) {
                resp.content.clear();
                resp.content.insert(k, v);
            }
        }
    };

    if let Some(components) = spec.components.as_mut() {
        for resp in components.responses.values_mut() {
            if let ReferenceOr::Item(r) = resp {
                collapse_media(r);
            }
        }
    }

    for (_, path_item) in spec.paths.paths.iter_mut() {
        if let ReferenceOr::Item(item) = path_item {
            item.parameters.retain(&keep_param);
            for op in [
                item.get.as_mut(),
                item.put.as_mut(),
                item.post.as_mut(),
                item.delete.as_mut(),
                item.options.as_mut(),
                item.head.as_mut(),
                item.patch.as_mut(),
                item.trace.as_mut(),
            ]
            .into_iter()
            .flatten()
            {
                op.parameters.retain(&keep_param);
                for resp in op.responses.responses.values_mut() {
                    if let ReferenceOr::Item(r) = resp {
                        collapse_media(r);
                    }
                }
                if let Some(ReferenceOr::Item(r)) = op.responses.default.as_mut() {
                    collapse_media(r);
                }

                // If an operation defines multiple 2xx status codes (e.g. 200 + 206), keep one primary 2xx.
                let success_codes: Vec<openapiv3::StatusCode> = op
                    .responses
                    .responses
                    .keys()
                    .filter(|k| matches!(k, openapiv3::StatusCode::Code(c) if (200..300).contains(c)))
                    .cloned()
                    .collect();
                if success_codes.len() > 1 {
                    let keep = if success_codes.contains(&openapiv3::StatusCode::Code(200)) {
                        openapiv3::StatusCode::Code(200)
                    } else if success_codes.contains(&openapiv3::StatusCode::Code(201)) {
                        openapiv3::StatusCode::Code(201)
                    } else {
                        success_codes[0].clone()
                    };
                    op.responses.responses.retain(|k, _| {
                        !matches!(k, openapiv3::StatusCode::Code(c) if (200..300).contains(c))
                            || *k == keep
                    });
                }
            }
        }
    }
}

const DEFAULT_OPENAPI_URL: &str =
    "https://raw.githubusercontent.com/tgdrive/teldrive/main/openapi/teldrive.openapi.yaml";

fn load_openapi_yaml(out_dir: &std::path::Path) -> String {
    println!("cargo:rerun-if-env-changed=TELDRIVE_OPENAPI_URL");
    println!("cargo:rerun-if-env-changed=TELDRIVE_OPENAPI_REFRESH");

    let url = env::var("TELDRIVE_OPENAPI_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_OPENAPI_URL.to_string());

    let cached_spec = out_dir.join("teldrive.openapi.yaml");
    let cached_url = out_dir.join("teldrive.openapi.url");
    let force_refresh = env::var("TELDRIVE_OPENAPI_REFRESH")
        .map(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes"))
        .unwrap_or(false);

    if !force_refresh
        && cached_spec.is_file()
        && fs::read_to_string(&cached_url).ok().as_deref() == Some(url.as_str())
    {
        if let Ok(raw) = fs::read_to_string(&cached_spec) {
            return raw;
        }
    }

    let raw = ureq::get(&url)
        .call()
        .unwrap_or_else(|e| panic!("failed to fetch OpenAPI spec from {url}: {e}"))
        .into_string()
        .unwrap_or_else(|e| panic!("failed to read OpenAPI response body from {url}: {e}"));

    let _ = fs::write(&cached_spec, &raw);
    let _ = fs::write(&cached_url, &url);
    raw
}

fn main() {
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let raw = load_openapi_yaml(&out_dir);
    let mut spec: OpenAPI = serde_yaml::from_str(&raw)
        .unwrap_or_else(|e| panic!("failed to parse OpenAPI 3.0 YAML: {e}"));

    sanitize_spec(&mut spec);

    let mut settings = progenitor::GenerationSettings::default();
    settings.with_interface(progenitor::InterfaceStyle::Positional);
    settings.with_tag(progenitor::TagStyle::Merged);

    let mut generator = progenitor::Generator::new(&settings);
    let tokens = generator
        .generate_tokens(&spec)
        .unwrap_or_else(|e| panic!("progenitor OpenAPI codegen failed: {e}"));

    let ast = syn::parse2(tokens).expect("failed to parse generated token stream");
    let formatted = prettyplease::unparse(&ast);

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let out_file = out_dir.join("teldrive_openapi_gen.rs");
    fs::write(&out_file, formatted).expect("failed to write generated OpenAPI client");
}
