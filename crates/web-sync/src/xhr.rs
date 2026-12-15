use fdl_core::remote::{Error, Http, Request, Response, Result};
use wasm_bindgen::JsCast;
use web_sys::{XmlHttpRequest, XmlHttpRequestResponseType};

pub struct Xhr { pub device: String }

fn js(e: wasm_bindgen::JsValue) -> String { e.as_string().or_else(|| e.dyn_ref::<js_sys::Error>().map(|e| String::from(e.message()))).unwrap_or_else(|| format!("{e:?}")) }

impl Http for Xhr {
    fn send(&self, req: Request) -> Result<Response> {
        let x = XmlHttpRequest::new().map_err(|e| Error::Other(js(e)))?;
        x.open_with_async(&req.method, &req.url, false).map_err(|e| Error::Other(js(e)))?;
        x.set_response_type(XmlHttpRequestResponseType::Arraybuffer);

        let contents = req.url.contains("/v1/objects/") || req.url.ends_with("/commit") || req.url.ends_with("/changes") || req.body.as_ref().is_some_and(|b| b.len() > 256 * 1024);
        x.set_timeout(if contents { 20 * 60_000 } else { 120_000 });
        for (k, v) in &req.headers {

            if k.eq_ignore_ascii_case("content-length") || k.eq_ignore_ascii_case("connection") { continue }
            x.set_request_header(k, v).map_err(|e| Error::Other(js(e)))?;
        }
        if !self.device.is_empty() { let _ = x.set_request_header("Kiku-Device", &self.device); }
        let sent = match &req.body { Some(b) => x.send_with_opt_u8_array(Some(b)), None => x.send() };

        if let Err(e) = sent { return Err(Error::Offline(js(e))) }
        let status = x.status().unwrap_or(0);
        if status == 0 { return Err(Error::Offline(format!("{} {}: no response", req.method, req.url))) }
        let headers = x.get_all_response_headers().unwrap_or_default().lines()
            .filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
        let body = x.response().ok().filter(|b| !b.is_null() && !b.is_undefined()).map(|b| js_sys::Uint8Array::new(&b).to_vec()).unwrap_or_default();
        Ok(Response { status, headers, body })
    }
}
