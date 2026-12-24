use uuid::Uuid;

#[derive(Debug)]
pub enum FileReaderError {
    IOErr(String),
    InternalFileNotFound,
    FileAlreadyRead(String),
    Unexpected,
    InvalidPath,
}

impl std::fmt::Display for FileReaderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FileReaderError::IOErr(err) => write!(f, "{err}"),
            FileReaderError::InternalFileNotFound => write!(f, "file not found"),
            FileReaderError::FileAlreadyRead(path) => write!(f, "{path} was already read"),
            FileReaderError::Unexpected => write!(f, "unexpected error"),
            FileReaderError::InvalidPath => write!(f, "invalid path"),
        }
    }
}

pub trait FileReader: Sized + Clone {
    /// Import and read a file into the reader.
    ///
    /// Returns the UUID of the file and a string containing the file's contents.
    fn import_file(
        &mut self,
        path: &str,
        parent_file: Option<uuid::Uuid>,
    ) -> Result<(Uuid, String), FileReaderError>;

    fn get_text(&self, uuid: uuid::Uuid) -> Option<String>;

    fn get_filename(&self, uuid: uuid::Uuid) -> Option<String>;

    fn get_base_file(&self) -> Option<uuid::Uuid>;
}
