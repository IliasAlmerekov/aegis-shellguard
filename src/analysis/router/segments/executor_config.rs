use super::executor_value::route_executor_value;
use super::{HomeState, RouteContext, RoutedTarget, is_assignment_only_stage};
use aegis_types::DegradationReason;

pub(super) fn env_prefix_executor_route(
    raw_tokens: &[&str],
    home: HomeState,
    ctx: &RouteContext<'_>,
) -> Vec<RoutedTarget> {
    routes_for_values(aegis_parser::prefix_executor_values(raw_tokens), home, ctx)
}

fn routes_for_values<'a>(
    values: impl IntoIterator<Item = &'a str>,
    home: HomeState,
    ctx: &RouteContext<'_>,
) -> Vec<RoutedTarget> {
    let mut routes = Vec::new();
    for value in values {
        let Some(route) = route_executor_value(value, home, ctx) else {
            continue;
        };
        if matches!(route, RoutedTarget::Unresolved { .. }) {
            return vec![route];
        }
        routes.push(route);
    }
    routes
}

pub(super) fn skip_assignment_keyword<'a>(tokens: &'a [&'a str]) -> &'a [&'a str] {
    aegis_parser::assignment_keyword_args(tokens).unwrap_or(tokens)
}

pub(super) fn assignment_stage_executor_routes(
    raw_tokens: &[&str],
    home: HomeState,
    ctx: &RouteContext<'_>,
) -> Vec<RoutedTarget> {
    let tokens = skip_assignment_keyword(raw_tokens);
    if !is_assignment_only_stage(tokens) {
        return Vec::new();
    }
    routes_for_values(aegis_parser::env_executor_values(tokens), home, ctx)
}

pub(super) fn option_value_executor_route<'a>(
    program: &str,
    raw_tokens: &[&str],
    tokens: &[&'a str],
    home: HomeState,
    ctx: &RouteContext<'_>,
) -> (Vec<RoutedTarget>, Vec<&'a str>) {
    let mut routes = Vec::new();
    let mut consumed = Vec::new();
    let args = tokens.get(1..).unwrap_or_default();
    for option in aegis_parser::option_executor_values(program, args) {
        let option_routes = if option.names_env_var {
            let resolved = aegis_parser::prefix_assignment_values(raw_tokens, option.value);
            if resolved.is_empty() {
                vec![RoutedTarget::Unresolved {
                    reason: DegradationReason::DynamicSource,
                }]
            } else {
                resolved
                    .into_iter()
                    .filter_map(|value| {
                        route_executor_value(&option.command_string(value), home, ctx)
                    })
                    .collect()
            }
        } else {
            route_executor_value(&option.command_string(option.value), home, ctx)
                .into_iter()
                .collect()
        };
        if let Some(token) = option.separate_token
            && !option_routes.is_empty()
        {
            consumed.push(token);
        }
        if let Some(unresolved) = option_routes
            .iter()
            .find(|route| matches!(route, RoutedTarget::Unresolved { .. }))
        {
            return (vec![unresolved.clone()], consumed);
        }
        routes.extend(option_routes);
    }
    (routes, consumed)
}
