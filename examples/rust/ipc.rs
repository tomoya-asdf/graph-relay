use std::{io::{BufReader,BufRead,Write},path::PathBuf,env};
fn main()->std::io::Result<()>{
    let dir=PathBuf::from(env::args().nth(1).expect("GraphRelay data directory"));
    #[cfg(windows)]
    let mut stream={
        let name=std::fs::read_to_string(dir.join("pipe"))?;
        assert!(name.starts_with(r"\\.\pipe\GraphRelay-"));
        std::fs::OpenOptions::new().read(true).write(true).open(name)?
    };
    #[cfg(unix)]
    let mut stream=std::os::unix::net::UnixStream::connect(dir.join("relay.sock"))?;
    let request=r#"{"jsonrpc":"2.0","method":"graph","id":1,"params":{"method":"GET","path":"/me"}}"#;
    writeln!(stream,"{request}")?;
    let mut reply=String::new();
    BufReader::new(stream).read_line(&mut reply)?;
    print!("{reply}");
    Ok(())
}
