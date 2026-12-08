use axum::{
	body::Body,
	extract::Request,
	http::{header, HeaderValue, StatusCode},
	middleware::{self, Next},
	response::{IntoResponse, Response},
	Router,
};
use hyper_util::rt::TokioIo;
use std::{env, error::Error, fs, sync::Arc};
use tokio::net::TcpStream;

struct Upstream {
	address: String,
	authorization: HeaderValue,
}

pub fn configure(router: Router) -> Result<Router, Box<dyn Error>> {
	let Ok(address) = env::var("WAYPOINT_SYNC_ADDRESS") else {
		return Ok(router);
	};
	let key = fs::read_to_string(env::var("WAYPOINT_SYNC_TOKEN_FILE")?)?;
	let key = key.trim();
	if key.len() != 64 || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
		return Err("The upstream device token is invalid".into());
	}
	let upstream = Arc::new(Upstream {
		address,
		authorization: HeaderValue::from_str(&format!("Bearer {key}"))?,
	});
	Ok(router.layer(middleware::from_fn(move |request: Request, next: Next| {
		let upstream = upstream.clone();
		async move {
			let path = request.uri().path();
			if !path.starts_with("/api/") || path == "/api/games" || path.starts_with("/api/games/") {
				return next.run(request).await;
			}
			match upstream.forward(request).await {
				Ok(response) => response,
				Err(error) => {
					eprintln!("Upstream sync unavailable: {error}");
					(StatusCode::BAD_GATEWAY, axum::Json(serde_json::json!({
						"error": "The shared sync server is unavailable. Your offline edits remain saved on this device."
					}))).into_response()
				}
			}
		}
	})))
}

impl Upstream {
	async fn forward(
		&self,
		mut request: Request,
	) -> Result<Response, Box<dyn Error + Send + Sync>> {
		let stream = TcpStream::connect(&self.address).await?;
		let (mut sender, connection) =
			hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
		tokio::spawn(async move {
			if let Err(error) = connection.await {
				eprintln!("Upstream connection closed: {error}");
			}
		});
		request
			.headers_mut()
			.insert(header::AUTHORIZATION, self.authorization.clone());
		request
			.headers_mut()
			.insert(header::HOST, HeaderValue::from_static("localhost"));
		request.headers_mut().remove(header::CONNECTION);
		let response = sender.send_request(request).await?;
		Ok(response.map(Body::new))
	}
}
