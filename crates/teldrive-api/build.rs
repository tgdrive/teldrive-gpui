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

    let ops_code = generate_tanstack_ops(&ast);
    let ops_file = out_dir.join("teldrive_openapi_ops.rs");
    fs::write(&ops_file, ops_code).expect("failed to write generated TanStack OpenAPI ops");
}

fn to_pascal_case(snake: &str) -> String {
    snake
        .split('_')
        .filter(|s| !s.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let mut s = first.to_uppercase().to_string();
                    s.push_str(chars.as_str());
                    s
                }
                None => String::new(),
            }
        })
        .collect()
}

fn extract_method_and_path(attrs: &[syn::Attribute]) -> Option<(String, String)> {
    for attr in attrs {
        if !attr.path().is_ident("doc") {
            continue;
        }
        let syn::Meta::NameValue(nv) = &attr.meta else {
            continue;
        };
        let syn::Expr::Lit(expr_lit) = &nv.value else {
            continue;
        };
        let syn::Lit::Str(lit) = &expr_lit.lit else {
            continue;
        };
        let text = lit.value();
        // Progenitor emits: "Sends a `GET` request to `/v1/channels`"
        if let Some(rest) = text.split("Sends a `").nth(1) {
            let (method, after_method) = rest.split_once("` request to `")?;
            let (path, _) = after_method.split_once('`')?;
            return Some((method.to_ascii_lowercase(), path.to_string()));
        }
    }
    None
}

enum ParamPass {
    Owned,
    Ref,
    Str,
    OptionRef,
    OptionStr,
}

fn convert_param_type(ty: &syn::Type) -> Option<(proc_macro2::TokenStream, ParamPass, bool)> {
    use quote::quote;
    let ty_str = quote!(#ty).to_string();
    if ty_str.contains("ByteStream") || ty_str.contains("Body") {
        return None;
    }

    // Handle `&'a str` and `&'a T`
    if let syn::Type::Reference(r) = ty {
        if let syn::Type::Path(p) = &*r.elem {
            if p.path.is_ident("str") {
                return Some((quote!(String), ParamPass::Str, false));
            }
        }
        let inner = qualify_types_path(&r.elem);
        return Some((inner, ParamPass::Ref, false));
    }

    // Handle `Option<...>`
    if let syn::Type::Path(tp) = ty {
        if let Some(seg) = tp.path.segments.last() {
            if seg.ident == "Option" {
                if let syn::PathArguments::AngleBracketed(args) = &seg.arguments {
                    if let Some(syn::GenericArgument::Type(inner_ty)) = args.args.first() {
                        if let syn::Type::Reference(r) = inner_ty {
                            if let syn::Type::Path(p) = &*r.elem {
                                if p.path.is_ident("str") {
                                    return Some((
                                        quote!(Option<String>),
                                        ParamPass::OptionStr,
                                        true,
                                    ));
                                }
                            }
                            let owned_inner = qualify_types_path(&r.elem);
                            return Some((
                                quote!(Option<#owned_inner>),
                                ParamPass::OptionRef,
                                true,
                            ));
                        }
                        let owned_inner = qualify_types_path(inner_ty);
                        return Some((quote!(Option<#owned_inner>), ParamPass::Owned, true));
                    }
                }
            }
        }
    }

    let owned = qualify_types_path(ty);
    Some((owned, ParamPass::Owned, false))
}

fn qualify_types_path(ty: &syn::Type) -> proc_macro2::TokenStream {
    let mut ty = ty.clone();
    rewrite_types_prefix(&mut ty);
    quote::quote!(#ty)
}

fn rewrite_types_prefix(ty: &mut syn::Type) {
    match ty {
        syn::Type::Path(tp) => {
            if let Some(first) = tp.path.segments.first() {
                if first.ident == "types" {
                    let mut new_path: syn::Path = syn::parse_quote!(crate::types);
                    for seg in tp.path.segments.iter().skip(1) {
                        new_path.segments.push(seg.clone());
                    }
                    tp.path = new_path;
                }
            }
            for seg in tp.path.segments.iter_mut() {
                if let syn::PathArguments::AngleBracketed(args) = &mut seg.arguments {
                    for arg in args.args.iter_mut() {
                        if let syn::GenericArgument::Type(inner) = arg {
                            rewrite_types_prefix(inner);
                        }
                    }
                }
            }
        }
        syn::Type::Reference(r) => rewrite_types_prefix(&mut r.elem),
        syn::Type::Tuple(t) => {
            for elem in t.elems.iter_mut() {
                rewrite_types_prefix(elem);
            }
        }
        _ => {}
    }
}

fn extract_response_type(output: &syn::ReturnType) -> Option<proc_macro2::TokenStream> {
    let syn::ReturnType::Type(_, ret_ty) = output else {
        return None;
    };
    let syn::Type::Path(tp) = ret_ty.as_ref() else {
        return None;
    };
    let res_seg = tp.path.segments.last()?;
    if res_seg.ident != "Result" {
        return None;
    }
    let syn::PathArguments::AngleBracketed(res_args) = &res_seg.arguments else {
        return None;
    };
    let Some(syn::GenericArgument::Type(syn::Type::Path(ok_tp))) = res_args.args.first() else {
        return None;
    };
    let rv_seg = ok_tp.path.segments.last()?;
    if rv_seg.ident != "ResponseValue" {
        return None;
    }
    let syn::PathArguments::AngleBracketed(rv_args) = &rv_seg.arguments else {
        return None;
    };
    let Some(syn::GenericArgument::Type(inner_ty)) = rv_args.args.first() else {
        return None;
    };
    let inner_str = quote::quote!(#inner_ty).to_string();
    if inner_str.contains("ByteStream") {
        return None;
    }
    Some(qualify_types_path(inner_ty))
}

enum NextCursorPath {
    Direct,
    ViaMeta,
}

fn collect_next_cursor_structs(ast: &syn::File) -> std::collections::HashMap<String, NextCursorPath> {
    let mut direct_structs = std::collections::HashSet::new();
    let mut meta_field_types: Vec<(String, String)> = Vec::new();

    for item in &ast.items {
        let syn::Item::Mod(m) = item else {
            continue;
        };
        if m.ident != "types" {
            continue;
        }
        let Some((_, mod_items)) = &m.content else {
            continue;
        };
        for mi in mod_items {
            let syn::Item::Struct(st) = mi else {
                continue;
            };
            let st_name = st.ident.to_string();
            let syn::Fields::Named(named) = &st.fields else {
                continue;
            };
            for field in &named.named {
                let Some(fident) = &field.ident else {
                    continue;
                };
                if fident == "next_cursor" {
                    direct_structs.insert(st_name.clone());
                } else if fident == "meta" {
                    if let syn::Type::Path(tp) = &field.ty {
                        if let Some(seg) = tp.path.segments.last() {
                            meta_field_types.push((st_name.clone(), seg.ident.to_string()));
                        }
                    }
                }
            }
        }
    }

    let mut out = std::collections::HashMap::new();
    for s in &direct_structs {
        out.insert(s.clone(), NextCursorPath::Direct);
    }
    for (parent, meta_ty) in meta_field_types {
        if direct_structs.contains(&meta_ty) {
            out.insert(parent, NextCursorPath::ViaMeta);
        }
    }
    out
}

fn response_struct_name(resp_ty: &proc_macro2::TokenStream) -> Option<String> {
    let ty: syn::Type = syn::parse2(resp_ty.clone()).ok()?;
    let syn::Type::Path(tp) = ty else {
        return None;
    };
    tp.path.segments.last().map(|s| s.ident.to_string())
}

fn generate_tanstack_ops(ast: &syn::File) -> String {
    use quote::{format_ident, quote};

    let next_cursor_map = collect_next_cursor_structs(ast);
    let mut items: Vec<proc_macro2::TokenStream> = Vec::new();

    for item in &ast.items {
        let syn::Item::Impl(imp) = item else {
            continue;
        };
        if imp.trait_.is_some() {
            continue;
        }
        let syn::Type::Path(self_ty) = imp.self_ty.as_ref() else {
            continue;
        };
        if self_ty.path.segments.last().map(|s| s.ident != "Client").unwrap_or(true) {
            continue;
        }

        for impl_item in &imp.items {
            let syn::ImplItem::Fn(func) = impl_item else {
                continue;
            };
            if !matches!(func.vis, syn::Visibility::Public(_)) || func.sig.asyncness.is_none() {
                continue;
            }
            // Skip generic methods (e.g. raw `Into<reqwest::Body>` streaming uploads).
            let has_type_params = func
                .sig
                .generics
                .params
                .iter()
                .any(|p| matches!(p, syn::GenericParam::Type(_)));
            if has_type_params {
                continue;
            }

            let Some((method, path)) = extract_method_and_path(&func.attrs) else {
                continue;
            };
            let Some(resp_ty) = extract_response_type(&func.sig.output) else {
                continue;
            };

            let fn_ident = &func.sig.ident;
            let fn_name = fn_ident.to_string();
            let struct_ident = format_ident!("{}", to_pascal_case(&fn_name));

            let mut fields = Vec::new();
            let mut call_args = Vec::new();
            let mut key_parts = Vec::new();
            let mut all_optional = true;
            let mut has_cursor_field = false;
            let mut supported = true;

            for input in &func.sig.inputs {
                let syn::FnArg::Typed(pat_ty) = input else {
                    continue;
                };
                let syn::Pat::Ident(pat_ident) = pat_ty.pat.as_ref() else {
                    supported = false;
                    break;
                };
                let param_ident = &pat_ident.ident;
                let Some((owned_ty, pass, is_opt)) = convert_param_type(&pat_ty.ty) else {
                    supported = false;
                    break;
                };
                if !is_opt {
                    all_optional = false;
                }
                if param_ident == "cursor" && owned_ty.to_string().contains("Cursor") {
                    has_cursor_field = true;
                }
                fields.push(quote!(pub #param_ident: #owned_ty));
                call_args.push(match pass {
                    ParamPass::Owned => quote!(self.#param_ident),
                    ParamPass::Ref => quote!(&self.#param_ident),
                    ParamPass::Str => quote!(self.#param_ident.as_str()),
                    ParamPass::OptionRef => quote!(self.#param_ident.as_ref()),
                    ParamPass::OptionStr => quote!(self.#param_ident.as_deref()),
                });
                key_parts.push(quote!(format!("{:?}", self.#param_ident)));
            }

            if !supported {
                continue;
            }

            let derives = if fields.is_empty() || all_optional {
                quote!(#[derive(Clone, Debug, Default)])
            } else {
                quote!(#[derive(Clone, Debug)])
            };

            let struct_def = if fields.is_empty() {
                quote! {
                    #derives
                    pub struct #struct_ident;
                }
            } else {
                quote! {
                    #derives
                    pub struct #struct_ident {
                        #(#fields,)*
                    }
                }
            };

            if method == "get" {
                let key_expr = if key_parts.is_empty() {
                    quote!(::gpui_tanstack::QueryKey::new(["get", Self::PATH]))
                } else {
                    quote! {{
                        let mut parts: ::std::vec::Vec<String> = vec![
                            "get".to_string(),
                            Self::PATH.to_string(),
                        ];
                        #(parts.push(#key_parts);)*
                        ::gpui_tanstack::QueryKey::new(parts)
                    }}
                };
                items.push(quote! {
                    #struct_def

                    impl ::gpui_tanstack::OpenApiQuery<crate::Client> for #struct_ident {
                        type Response = #resp_ty;
                        const PATH: &'static str = #path;
                        const PREFIX: &'static [&'static str] = &["get", #path];

                        fn query_key(&self) -> ::gpui_tanstack::QueryKey {
                            #key_expr
                        }

                        fn fetch(
                            self,
                            client: crate::Client,
                        ) -> ::gpui_tanstack::BoxFuture<'static, Result<Self::Response, ::gpui_tanstack::QueryError>> {
                            Box::pin(async move {
                                client
                                    .#fn_ident(#(#call_args),*)
                                    .await
                                    .map(|r| r.into_inner())
                                    .map_err(|e| crate::api_err_to_query_error(crate::ApiError::from_progenitor(e)))
                            })
                        }
                    }
                });

                if has_cursor_field {
                    if let Some(resp_name) = response_struct_name(&resp_ty) {
                        if let Some(cursor_path) = next_cursor_map.get(&resp_name) {
                            let next_cursor_expr = match cursor_path {
                                NextCursorPath::Direct => quote! {
                                    response.next_cursor.as_ref().map(|c| c.to_string())
                                },
                                NextCursorPath::ViaMeta => quote! {
                                    response.meta.next_cursor.as_ref().map(|c| c.to_string())
                                },
                            };
                            items.push(quote! {
                                impl ::gpui_tanstack::OpenApiInfiniteQuery<crate::Client> for #struct_ident {
                                    fn with_cursor(&self, cursor: Option<String>) -> Self {
                                        let mut next = self.clone();
                                        next.cursor = cursor.and_then(|c| {
                                            <crate::types::Cursor as ::std::str::FromStr>::from_str(&c).ok()
                                        });
                                        next
                                    }

                                    fn next_cursor(response: &Self::Response) -> Option<String> {
                                        #next_cursor_expr
                                    }
                                }
                            });
                        }
                    }
                }
            } else {
                items.push(quote! {
                    #struct_def

                    impl ::gpui_tanstack::OpenApiMutation<crate::Client> for #struct_ident {
                        type Response = #resp_ty;
                        const NAME: &'static str = #fn_name;
                        const METHOD: &'static str = #method;
                        const PATH: &'static str = #path;

                        fn execute(
                            self,
                            client: crate::Client,
                        ) -> ::gpui_tanstack::BoxFuture<'static, Result<Self::Response, ::gpui_tanstack::QueryError>> {
                            Box::pin(async move {
                                client
                                    .#fn_ident(#(#call_args),*)
                                    .await
                                    .map(|r| r.into_inner())
                                    .map_err(|e| crate::api_err_to_query_error(crate::ApiError::from_progenitor(e)))
                            })
                        }
                    }
                });
            }
        }
    }

    let file_tokens = quote! {
        #(#items)*
    };
    let parsed: syn::File = syn::parse2(file_tokens).expect("failed to parse generated ops");
    prettyplease::unparse(&parsed)
}
