//! 分離したテスト環境用の単体モック。配布物には含めない。
use grelay_core::{Error, J, obj, reply};
use std::io::{self, BufRead};
pub fn main() {
    let mut cache = "CurrentUser";
    for l in io::stdin().lock().lines().map_while(Result::ok) {
        let q = J::parse(&l).unwrap();
        let p = &q["params"];
        #[cfg(windows)]
        if q["method"].s() == "login" {
            unsafe extern "system" {
                fn GetConsoleWindow() -> *mut std::ffi::c_void;
            }
            // サインイン画面を開かず WAM の親ウィンドウ要件を検査する。
            assert_eq!(
                unsafe { GetConsoleWindow() }.is_null(),
                p["deviceCode"].yes()
            );
        }
        if q["method"].s() == "login" && p["sessionOnly"].yes() {
            cache = "Process";
        }
        if q["method"].s() == "login" && p["deviceCode"].yes() {
            println!("{}", obj!("device"=>"mock-device-notification"));
        }
        let result = match q["method"].s() {
            "doctor" => Ok(obj!("fixture"=>true)),
            "login" | "resume" | "status" => Ok(
                obj!("tenant"=>"test","clientId"=>"test","authType"=>"Delegated","accountSource"=>"Account","account"=>if std::env::var_os("MOCK_MISMATCH").is_some(){"other"}else{"demo"},"scopes"=>vec![J::from("User.Read")],"cache"=>cache),
            ),
            "logout" => Ok(obj!("authenticated"=>false)),
            "graph" => match p["path"].s() {
                "/items/delta" => Ok(
                    obj!("status"=>200u64,"body"=>obj!("value"=>vec![J::from("initial")],"@odata.nextLink"=>"https://graph.microsoft.com/v1.0/items/page")),
                ),
                "/items/page" => Ok(
                    obj!("status"=>200u64,"body"=>obj!("value"=>vec![J::from("end")],"@odata.deltaLink"=>"https://graph.microsoft.com/v1.0/items/delta?token=SECRET")),
                ),
                "/items/delta?token=SECRET" => Ok(
                    obj!("status"=>200u64,"body"=>obj!("value"=>vec![J::from("changed")],"@odata.deltaLink"=>"https://graph.microsoft.com/v1.0/items/delta?token=SECRET")),
                ),
                "/exit" => std::process::exit(1),
                "/timeout" => {
                    std::thread::sleep(std::time::Duration::from_secs(10));
                    Ok(J::Null)
                }
                "/denied" => Ok(
                    obj!("status"=>403u64,"body"=>obj!("error"=>obj!("code"=>"Forbidden","message"=>"SECRET"))),
                ),
                "/page" => Ok(
                    obj!("status"=>200u64,"body"=>obj!("value"=>vec![J::from("一")],"@odata.nextLink"=>"https://graph.microsoft.com/v1.0/page2")),
                ),
                "/page2" => Ok(obj!("status"=>200u64,"body"=>obj!("value"=>vec![J::from("二")]))),
                "/file" if p["download"].yes() => {
                    Ok(obj!("status"=>200u64,"body"=>obj!("hex"=>"0061ff")))
                }
                _ => Ok(
                    obj!("status"=>200u64,"body"=>obj!("pid"=>u64::from(std::process::id()),"id"=>"mock-id","displayName"=>"Example","name"=>"日本語","path"=>p["path"].clone(),"method"=>p["method"].clone(),"body"=>p["bodyJson"].clone(),"upload"=>p["upload"].clone())),
                ),
            },
            _ => Err(Error::input("unexpected operation")),
        };
        println!("{}", reply(q["id"].clone(), result))
    }
}
