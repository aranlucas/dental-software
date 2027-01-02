//! Clinical photography. The camera stays on this device. Only reviewed
//! RGB stills enter this short-lived upload area during filing. The originals,
//! mount draft and receipt commit together after the final identity check.
use super::*;

pub(crate) const RECORD: &str = "camera_acquisitions";
const MAX_PIXELS: usize = 1_600_000;
const TTL: i64 = 300;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/capture.js",
            asset("text/javascript", include_str!("../../static/capture.js")),
        )
        .route(
            "/capture.css",
            asset("text/css", include_str!("../../static/capture.css")),
        )
        .route(
            "/desktop-camera.js",
            asset(
                "text/javascript",
                include_str!("../../static/desktop-camera.js"),
            ),
        )
        .route("/api/capture/access", post(access))
        .route("/api/capture/frame", post(stage))
        .route("/api/capture/discard", post(discard))
        .route("/api/capture/file", post(file))
}

// Desktop polls must never extend the idle timeout. Bind camera ownership
// to this exact staff session, patient identifier and reviewed demographics.
async fn access(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "identity"])?;
    let c = lock(&db)?;
    let (pid, session) = verify(&c, &h, &v)?;
    Ok(Json(
        json!({"binding":sha256_hex(&json!([session,pid,v["identity"]]).to_string())}),
    ))
}
fn prepare(c: &Connection) -> ApiResult<()> {
    c.execute_batch("CREATE TEMP TABLE IF NOT EXISTS camera_frames(
      session TEXT NOT NULL,patient_id INTEGER NOT NULL,batch TEXT NOT NULL,slot INTEGER NOT NULL,
      identity TEXT NOT NULL,expires INTEGER NOT NULL,width INTEGER NOT NULL,height INTEGER NOT NULL,
      digest TEXT NOT NULL,original BLOB NOT NULL, PRIMARY KEY(session,batch,slot));")?;
    c.execute("DELETE FROM temp.camera_frames WHERE expires<=? OR session NOT IN(SELECT session_id FROM sessions)",[Utc::now().timestamp()])?;
    Ok(())
}
fn batch(v: &Value) -> ApiResult<&str> {
    let id = text(v, "request_id")?;
    if !(16..=128).contains(&id.len())
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return Err(bad("Invalid camera session."));
    }
    Ok(id)
}
fn verify(c: &Connection, h: &HeaderMap, v: &Value) -> ApiResult<(i64, String)> {
    let pid = integer(v, "patient_id")?;
    let session = auth::access::current(c, h)?.0;
    auth::permissions::guard(c, RECORD, None, v)?;
    clinical_links::identity(c, v)?;
    duplicates::consolidation::working(c, pid)?;
    Ok((pid, session))
}
fn shape_of(v: &Value) -> ApiResult<(usize, usize)> {
    let w = integer(v, "width")?;
    let h = integer(v, "height")?;
    if !(64..=2560).contains(&w) || !(64..=2560).contains(&h) || w * h > MAX_PIXELS as i64 {
        return Err(bad(
            "Use a camera frame from 64 pixels per side up to 1.6 megapixels.",
        ));
    }
    Ok((w as usize, h as usize))
}
fn encode(w: usize, h: usize, pixels: &[u8]) -> ApiResult<Vec<u8>> {
    let invalid = |_| bad("Unable to encode this camera frame.");
    let mut png = vec![];
    {
        let mut encoder = png::Encoder::new(&mut png, w as u32, h as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().map_err(invalid)?;
        writer.write_image_data(pixels).map_err(invalid)?;
        writer.finish().map_err(invalid)?;
    }
    if png.len() > MAX {
        return Err(bad("Choose a smaller camera resolution."));
    }
    Ok(png)
}
async fn stage(
    State(db): State<Db>,
    h: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "request_id",
            "patient_id",
            "identity",
            "slot",
            "width",
            "height",
            "pixels",
            "digest",
        ],
    )?;
    let slot = integer(&v, "slot")?;
    if !(0..24).contains(&slot) {
        return Err(bad("Select a camera view."));
    }
    let (width, height) = shape_of(&v)?;
    batch(&v)?;
    {
        let c = lock(&db)?;
        verify(&c, &h, &v)?;
    }
    let data = v["pixels"].take();
    let digest = text(&v, "digest")?.to_owned();
    let png = tokio::task::spawn_blocking(move || {
        let invalid = || bad("The camera image changed. Review the saved view before retrying.");
        let encoded = data
            .as_str()
            .filter(|s| s.len() == width * height * 4)
            .ok_or_else(invalid)?;
        let rgb = STANDARD.decode(encoded).map_err(|_| invalid())?;
        if rgb.len() != width * height * 3 || sha256_bytes(&rgb) != digest {
            return Err(invalid());
        }
        encode(width, height, &rgb)
    })
    .await
    .map_err(|_| bad("The camera capture could not be prepared."))??;
    let mut c = lock(&db)?;
    let (pid, session) = verify(&c, &h, &v)?;
    prepare(&c)?;
    let tx = c.transaction()?;
    let key = batch(&v)?;
    let identity = sha256_hex(&v["identity"].to_string());
    let expires = Utc::now().timestamp() + TTL;
    tx.execute("INSERT INTO temp.camera_frames(session,patient_id,batch,slot,identity,expires,width,height,digest,original) VALUES(?,?,?,?,?,?,?,?,?,?)
        ON CONFLICT(session,batch,slot) DO UPDATE SET patient_id=excluded.patient_id,identity=excluded.identity,expires=excluded.expires,width=excluded.width,
        height=excluded.height,digest=excluded.digest,original=excluded.original",
        params![session,pid,key,slot,identity,expires,width as i64,height as i64,text(&v,"digest")?,png])?;
    let size: i64 = tx.query_row(
        "SELECT sum(length(original)) FROM temp.camera_frames",
        [],
        |r| r.get(0),
    )?;
    if size > 160 * 1024 * 1024 {
        return Err(bad(
            "Finish or cancel another photo upload, then try again.",
        ));
    }
    tx.commit()?;
    Ok(Json(
        json!({"slot":slot,"digest":v["digest"],"width":width,"height":height}),
    ))
}
fn clear(c: &Connection, session: &str, key: &str) -> ApiResult<()> {
    c.execute(
        "DELETE FROM temp.camera_frames WHERE session=? AND batch=?",
        params![session, key],
    )?;
    Ok(())
}
async fn discard(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["request_id"])?;
    let c = lock(&db)?;
    let session = auth::access::current(&c, &h)?.0;
    prepare(&c)?;
    clear(&c, &session, batch(&v)?)?;
    Ok(Json(json!({"discarded":true})))
}
struct Filing<'a> {
    c: &'a Connection,
    session: &'a str,
    key: &'a str,
    identity: String,
    pid: i64,
    day: NaiveDate,
    duplicates: bool,
}
impl Filing<'_> {
    fn store(&self, slot: usize, view: &Value) -> ApiResult<(Value, Value)> {
        let current = &view["frame"];
        object(view, &["label", "frame"])?;
        let label = short(view, "label")?;
        if current.is_null() {
            return Ok((json!({"label":label,"document_id":null}), Value::Null));
        }
        object(
            current,
            &[
                "digest", "width", "height", "tooth", "note", "kind", "rotation", "flip_x",
            ],
        )?;
        choice(current, "kind", &["intraoral", "extraoral"])?;
        let kind = text(current, "kind")?;
        let tooth = optional(current, "tooth")?;
        if kind == "extraoral" && !tooth.is_empty() {
            return Err(bad("Clear the tooth on an extraoral photo."));
        }
        let (w, h) = shape_of(current)?;
        let digest = text(current, "digest")?;
        let bytes:Vec<u8>=self.c.query_row(
      "SELECT original FROM temp.camera_frames WHERE session=? AND batch=? AND slot=? AND patient_id=? AND identity=? AND digest=? AND width=? AND height=? AND expires>?",
      params![self.session,self.key,slot as i64,self.pid,self.identity,digest,w as i64,h as i64,Utc::now().timestamp()],|r|r.get(0)).optional()?
      .ok_or_else(||conflict("A photo expired or changed. Check the patient and upload the reviewed views again."))?;
        if !self.duplicates {
            let duplicate:bool=self.c.query_row("SELECT EXISTS(SELECT 1 FROM files f JOIN records r ON f.id=r.id WHERE r.kind='documents'
             AND json_extract(r.data,'$.patient_id')=? AND length(f.content)=? AND f.content=?)",
             params![self.pid,bytes.len() as i64,bytes],|r|r.get(0))?;
            if duplicate {
                return Err(conflict(
                    "A photo matches another original on this chart. Retake it or explicitly allow a separate copy.",
                ));
            }
        }
        let category = if kind == "intraoral" {
            "Intraoral photo"
        } else {
            "Extraoral photo"
        };
        let name = format!("{} - {label}.png", self.day);
        let meta = json!({"patient_id":self.pid,"name":name,"media_type":"image/png","service_date":self.day,"category":category,
        "tooth":tooth,"note":optional(current,"note")?,"revision":1});
        imaging::validate_metadata(&meta)?;
        let doc = store_bytes(self.c, meta, &bytes)?;
        let original = json!({"slot":slot,"label":label,"width":w,"height":h,"pixel_digest":digest,"file_digest":sha256_bytes(&bytes),
           "kind":kind,"tooth":tooth,"document_id":doc["id"],"byte_count":bytes.len()});
        let placed = json!({"label":label,"document_id":doc["id"],"document_revision":1,"rotation":current["rotation"],"flip_x":current["flip_x"]});
        Ok((placed, original))
    }
}
async fn file(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "identity",
            "request_id",
            "confirm",
            "permission",
            "allow_duplicates",
            "title",
            "columns",
            "mount_id",
            "appointment",
            "service_date",
            "provider",
            "views",
        ],
    )?;
    let key = batch(&v)?;
    let day = past_day(&v, "service_date")?;
    let (columns, _) = shape(&v, "views")?;
    if v["permission"] != true {
        return Err(bad(
            "Confirm permission to file these clinical photographs.",
        ));
    }
    let duplicates = v["allow_duplicates"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to allow duplicate originals."))?;
    let mut c = lock(&db)?;
    let (pid, session) = verify(&c, &h, &v)?;
    prepare(&c)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = workflow::signed_attempt(&tx, RECORD, &v)?;
    if let Some(previous) = prior {
        clear(&tx, &session, key)?;
        tx.commit()?;
        return Ok(Json(previous));
    }
    let appt = &v["appointment"];
    if !appt.is_null() {
        object(appt, &["id", "start", "provider", "status"])?;
        let a = on_patient(&tx, pid, "appointments", integer(appt, "id")?)?;
        if ["provider", "status", "start"]
            .iter()
            .any(|k| a[*k] != appt[*k])
            || appt["provider"] != v["provider"]
        {
            return Err(conflict(
                "The appointment changed. Verify the patient, date and provider again.",
            ));
        }
    }
    let filing = Filing {
        c: &tx,
        session: &session,
        key,
        identity: sha256_hex(&v["identity"].to_string()),
        pid,
        day,
        duplicates,
    };
    let mut placed = vec![];
    let mut originals = vec![];
    for (slot, view) in v["views"].as_array().unwrap().iter().enumerate() {
        let (entry, original) = filing.store(slot, view)?;
        placed.push(entry);
        if !original.is_null() {
            originals.push(original);
        }
    }
    if originals.is_empty() {
        return Err(bad("Keep at least one photograph before filing."));
    }
    let draft = json!({"patient_id":pid,"appointment_id":appt["id"],"request_id":sha256_hex(&format!("camera-series-{key}")),
        "title":short(&v,"title")?,"provider":short(&v,"provider")?,"mount_id":v["mount_id"],"columns":columns,"service_date":day,"slots":placed,"status":"draft"});
    let (status, Json(series)) = create_series(&tx, draft)?;
    if status != StatusCode::CREATED {
        return Err(conflict("Check the existing photo series before filing."));
    }
    let saved = create(
        &tx,
        RECORD,
        json!({"patient_id":pid,"service_date":day,"series_id":series["id"],"appointment_id":appt["id"],"provider":series["provider"],
       "title":series["title"],"columns":columns,"views":originals,"permission":true,"allow_duplicates":duplicates,
       "request_id":key,"fingerprint":fingerprint}),
    )?;
    clear(&tx, &session, key)?;
    tx.commit()?;
    Ok(Json(saved))
}
