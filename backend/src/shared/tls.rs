use axum::{Router, http::header, routing::get};

pub const LAB_CERT_PEM: &str = include_str!("../../../shared/tls/lab.crt");

pub fn routes() -> Router<crate::manager::Shared> {
    Router::new().route(
        "/api/tls/lab.crt",
        get(|| async {
            (
                [
                    (header::CONTENT_TYPE, "application/x-pem-file"),
                    (header::CONTENT_DISPOSITION, "attachment; filename=lab.crt"),
                ],
                LAB_CERT_PEM,
            )
        }),
    )
}
