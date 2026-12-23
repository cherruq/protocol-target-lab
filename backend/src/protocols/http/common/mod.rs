use axum::{Router, http::header, routing::get};

pub fn routes() -> Router<crate::manager::Shared> {
    Router::new().route(
        "/api/tls/lab.crt",
        get(|| async {
            (
                [
                    (header::CONTENT_TYPE, "application/x-pem-file"),
                    (header::CONTENT_DISPOSITION, "attachment; filename=lab.crt"),
                ],
                include_str!("../../../../../protocols/http/common/tls/lab.crt"),
            )
        }),
    )
}
