use objc2_foundation::{NSError, NSHTTPURLResponse, NSString, NSURL, NSURLResponse, NSURLSession, NSURLSessionConfiguration};
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

pub fn download(url: &str, to: &Path, testing: bool, received: impl Fn(u64)) -> Result<(), String> {
    if !(url.starts_with("https://") || testing && url.starts_with("http://")) { return Err(format!("{url}: not https")); }
    objc2::rc::autoreleasepool(|_| {
        let ns_url = NSURL::URLWithString(&NSString::from_str(url)).ok_or_else(|| format!("{url}: not a URL"))?;
        let config = NSURLSessionConfiguration::defaultSessionConfiguration();
        config.setTimeoutIntervalForRequest(15.);
        config.setTimeoutIntervalForResource(1800.);
        let session = NSURLSession::sessionWithConfiguration(&config);
        let (tx, rx) = mpsc::channel::<Result<(), String>>();
        let to = to.to_path_buf();

        let done = block2::RcBlock::new(move |file: *mut NSURL, resp: *mut NSURLResponse, err: *mut NSError| {
            let (file, resp, err) = unsafe { (file.as_ref(), resp.as_ref(), err.as_ref()) };
            let got = match (err, file) {
                (Some(e), _) => Err(e.localizedDescription().to_string()),
                (None, None) => Err("no file".into()),
                (None, Some(file)) => match resp.and_then(|r| r.downcast_ref::<NSHTTPURLResponse>()).map(|r| r.statusCode()) {
                    Some(s) if !(200..300).contains(&s) => Err(format!("HTTP {s}")),
                    _ => file.path().ok_or_else(|| "no file".to_string()).and_then(|p| {
                        let from = std::path::PathBuf::from(p.to_string());
                        std::fs::rename(&from, &to).or_else(|_| std::fs::copy(&from, &to).map(|_| ())).map_err(|e| e.to_string())
                    }),
                },
            };
            let _ = tx.send(got);
        });

        let task = unsafe { session.downloadTaskWithURL_completionHandler(&ns_url, &done) };
        task.resume();
        session.finishTasksAndInvalidate();
        loop {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(got) => return got,
                Err(mpsc::RecvTimeoutError::Timeout) => received(task.countOfBytesReceived().max(0) as u64),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err("the download ended without an answer".into()),
            }
        }
    })
}

pub struct NsHttp { session: objc2::rc::Retained<NSURLSession> }

unsafe impl Send for NsHttp {}
unsafe impl Sync for NsHttp {}

impl NsHttp {
    pub fn new() -> Self {
        let config = NSURLSessionConfiguration::ephemeralSessionConfiguration();
        config.setTimeoutIntervalForRequest(30.);
        config.setTimeoutIntervalForResource(300.);
        config.setHTTPShouldSetCookies(false);
        NsHttp { session: NSURLSession::sessionWithConfiguration(&config) }
    }
}

impl fdl_core::remote::Http for NsHttp {
    fn send(&self, req: fdl_core::remote::Request) -> fdl_core::remote::Result<fdl_core::remote::Response> {
        use fdl_core::remote::{Error, Response};
        use objc2_foundation::{NSData, NSMutableURLRequest};
        let t = web_time::Instant::now();
        let (method, path) = (req.method.clone(), req.url.split('?').next().unwrap_or("").to_string());
        let r = objc2::rc::autoreleasepool(|_| {
            let url = NSURL::URLWithString(&NSString::from_str(&req.url)).ok_or_else(|| Error::Other(format!("{}: not a URL", req.url)))?;
            let r = NSMutableURLRequest::requestWithURL(&url);
            r.setHTTPMethod(&NSString::from_str(&req.method));
            r.setValue_forHTTPHeaderField(Some(&NSString::from_str(concat!("Kiku/", env!("CARGO_PKG_VERSION")))), &NSString::from_str("User-Agent"));
            for (k, v) in &req.headers { r.setValue_forHTTPHeaderField(Some(&NSString::from_str(v)), &NSString::from_str(k)); }
            if let Some(b) = &req.body { r.setHTTPBody(Some(&NSData::with_bytes(b))); }
            let (tx, rx) = mpsc::channel::<fdl_core::remote::Result<Response>>();
            let done = block2::RcBlock::new(move |data: *mut NSData, resp: *mut NSURLResponse, err: *mut NSError| {
                let (data, resp, err) = unsafe { (data.as_ref(), resp.as_ref(), err.as_ref()) };
                let got = match (err, resp.and_then(|r| r.downcast_ref::<NSHTTPURLResponse>())) {
                    (Some(e), _) => {
                        let m = e.localizedDescription().to_string();

                        Err(if e.domain().to_string() == "NSURLErrorDomain" { Error::Offline(m) } else { Error::Other(m) })
                    }
                    (None, None) => Err(Error::Other("no answer".into())),
                    (None, Some(h)) => {
                        let fields = h.allHeaderFields();
                        let headers = fields.allKeys().iter().filter_map(|k| {
                            let v = fields.objectForKey(&k)?;
                            Some((k.downcast_ref::<NSString>()?.to_string(), v.downcast_ref::<NSString>()?.to_string()))
                        }).collect();
                        Ok(Response { status: h.statusCode().clamp(0, 999) as u16, headers, body: data.map(|d| d.to_vec()).unwrap_or_default() })
                    }
                };
                let _ = tx.send(got);
            });

            let task = unsafe { self.session.dataTaskWithRequest_completionHandler(&r, &done) };
            task.resume();
            rx.recv().unwrap_or_else(|_| Err(Error::Other("the request ended without an answer".into())))
        });

        if std::env::var_os("QUIET_CLOUD_TRACE").is_some() {
            let what = match &r { Ok(x) => x.status.to_string(), Err(e) => e.to_string() };
            eprintln!("[cloud] {method} {} {what} {} ms", path.split_once("://").map_or("", |(_, p)| p.find('/').map_or("", |i| &p[i..])), t.elapsed().as_millis());
        }
        r
    }
}
