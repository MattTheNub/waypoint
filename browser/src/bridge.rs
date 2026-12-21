use crate::app::{self, Event};

#[link(wasm_import_module = "browser")]
unsafe extern "C" {
	fn render(pointer: *const u8, length: usize);
	fn modal(pointer: *const u8, length: usize);
	fn calc_output(error: bool, pointer: *const u8, length: usize);
	fn showdown_damage(input: *const u8, length: usize, output: *mut u8, capacity: usize) -> usize;
	fn form_error(pointer: *const u8, length: usize);
	fn notify(pointer: *const u8, length: usize);
	fn request(
		token: u32,
		post: bool,
		url: *const u8,
		url_len: usize,
		body: *const u8,
		body_len: usize,
	);
	fn navigate(pointer: *const u8, length: usize, replace: bool);
	fn back();
	fn dismiss_calc_history(pointer: *const u8, length: usize);
	fn focus_element(pointer: *const u8, length: usize);
	fn picker(id: *const u8, id_len: usize, html: *const u8, html_len: usize, active: i32);
	fn set_species(id: *const u8, id_len: usize, species: *const u8, species_len: usize);
	fn encounter_updated(pointer: *const u8, length: usize) -> bool;
	fn encounter_failed(pointer: *const u8, length: usize);
	fn clipboard(pointer: *const u8, length: usize);
	fn offline_output(pointer: *const u8, length: usize);
	fn report_error(pointer: *const u8, length: usize);
	fn calc_drafts(id: *const u8, id_len: usize, data: *const u8, data_len: usize);
	pub fn poll_after(milliseconds: u32);
	pub fn overlay_style();
}

// The host consumes outgoing slices synchronously. Incoming slices are allocated by Wasm
// and transferred back to Rust as a single owned byte buffer per callback.
#[unsafe(no_mangle)]
extern "C" fn allocate(length: usize) -> *mut u8 {
	Box::into_raw(vec![0_u8; length].into_boxed_slice()).cast::<u8>()
}

#[unsafe(no_mangle)]
extern "C" fn init() {
	std::panic::set_hook(Box::new(|info| {
		let message = info.to_string();
		unsafe { report_error(message.as_ptr(), message.len()) };
	}));
}

unsafe fn take_bytes(pointer: *mut u8, length: usize) -> Box<[u8]> {
	unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(pointer, length)) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn event(pointer: *mut u8, length: usize) {
	let bytes = unsafe { take_bytes(pointer, length) };
	if let Ok(event) = serde_json::from_slice::<Event>(&bytes) {
		app::with_app(|app| app.event(event));
	}
}

#[unsafe(no_mangle)]
unsafe extern "C" fn import_save(pointer: *mut u8, length: usize) {
	let bytes = unsafe { take_bytes(pointer, length) };
	app::with_app(|app| app.import_save(&bytes));
}

#[unsafe(no_mangle)]
unsafe extern "C" fn response(token: u32, status: u16, pointer: *mut u8, length: usize) {
	let bytes = unsafe { take_bytes(pointer, length) };
	app::with_app(|app| app.receive(token, status, &bytes));
}

#[unsafe(no_mangle)]
unsafe extern "C" fn offline_catalog(pointer: *mut u8, length: usize) -> bool {
	let bytes = unsafe { take_bytes(pointer, length) };
	crate::offline::register(&bytes)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn offline_operation(pointer: *mut u8, length: usize) {
	let bytes = unsafe { take_bytes(pointer, length) };
	let output = crate::offline::execute(&bytes)
		.unwrap_or_else(|error| serde_json::json!({ "error": error }));
	let output = output.to_string();
	unsafe { offline_output(output.as_ptr(), output.len()) };
}

pub fn show(html: &str) {
	unsafe { render(html.as_ptr(), html.len()) }
}

pub fn show_modal(html: &str) {
	unsafe { modal(html.as_ptr(), html.len()) }
}

pub fn store_calc_drafts(id: u64, data: &str) {
	let id = id.to_string();
	unsafe { calc_drafts(id.as_ptr(), id.len(), data.as_ptr(), data.len()) }
}

pub fn show_calc_output(value: &str, error: bool) {
	unsafe { calc_output(error, value.as_ptr(), value.len()) }
}

pub fn calculate_showdown<T: serde::de::DeserializeOwned>(input: &serde_json::Value) -> Option<T> {
	let input = serde_json::to_vec(input).ok()?;
	let mut output = vec![0; 4096];
	let read = |output: &mut [u8]| unsafe {
		showdown_damage(
			input.as_ptr(),
			input.len(),
			output.as_mut_ptr(),
			output.len(),
		)
	};
	let mut length = read(&mut output);
	if length > output.len() {
		output.resize(length, 0);
		length = read(&mut output);
	}
	serde_json::from_slice(output.get(..length)?).ok()
}

pub fn show_form_error(message: &str) {
	unsafe { form_error(message.as_ptr(), message.len()) }
}

pub fn toast(message: &str) {
	unsafe { notify(message.as_ptr(), message.len()) }
}

pub fn send(token: u32, url: &str, body: Option<&str>) {
	let data = body.unwrap_or_default();
	unsafe {
		request(
			token,
			body.is_some(),
			url.as_ptr(),
			url.len(),
			data.as_ptr(),
			data.len(),
		)
	}
}

pub fn set_location(url: &str, replace: bool) {
	unsafe { navigate(url.as_ptr(), url.len(), replace) }
}

pub fn history_back() {
	unsafe { back() }
}

pub fn close_calc_history(url: &str) {
	unsafe { dismiss_calc_history(url.as_ptr(), url.len()) }
}

pub fn focus_on(id: &str) {
	unsafe { focus_element(id.as_ptr(), id.len()) }
}

pub fn show_picker(id: &str, html: &str, active: Option<usize>) {
	unsafe {
		picker(
			id.as_ptr(),
			id.len(),
			html.as_ptr(),
			html.len(),
			active.map_or(-1, |index| index as i32),
		)
	}
}

pub fn choose_species(id: &str, species: &str) {
	unsafe { set_species(id.as_ptr(), id.len(), species.as_ptr(), species.len()) }
}

pub fn update_encounter(data: &str) -> bool {
	unsafe { encounter_updated(data.as_ptr(), data.len()) }
}

pub fn encounter_error(data: &str) {
	unsafe { encounter_failed(data.as_ptr(), data.len()) }
}

pub fn copy(value: &str) {
	unsafe { clipboard(value.as_ptr(), value.len()) }
}
