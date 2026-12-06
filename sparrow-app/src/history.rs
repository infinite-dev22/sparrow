use std::path::PathBuf;

use sparrow_core::buffer::Buffer;

#[derive(Clone)]
pub struct DocumentHistory {
    pub buffer: Buffer,
    pub commit_id: Option<String>,
    // path: PathBuf,
    // version: String,
    // styles: Arc<Spans<Style>>,
    // line_styles: Rc<RefCell<LineStyles>>,
    // text_layouts: Rc<RefCell<TextLayoutCache>>,
}

impl DocumentHistory {
    pub fn new(
        _path: PathBuf,
        _version: String,
        content: &str,
        commit_id: Option<String>,
    ) -> Self {
        Self {
            buffer: Buffer::new(content),
            commit_id,
            // path,
            // version,
            // styles: Arc::new(Spans::default()),
            // line_styles: Rc::new(RefCell::new(LineStyles::new())),
            // text_layouts: Rc::new(RefCell::new(TextLayoutCache::new())),
        }
    }
}
