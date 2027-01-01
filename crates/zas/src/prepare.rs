//! 准备第一张照片。
//!
//! Windows Defender 会在程序首次运行时、系统重启后、自身更新或服务重新启动后完整扫描可执行文件，
//! 导致下一次打开图片明显变慢。这里通过当前用户的计划任务，在登录以及 Defender 更新或启动时短暂运行
//! `zas.exe --preparar`，让系统提前完成扫描；进程只做启动扫描相关准备，不显示窗口并立即退出。

use crate::dinamico;
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, Error, HRESULT, Result};

/// 只带这一个参数启动时，进程作为后台准备任务运行并立即退出。
pub const PREPARE_ARG: &str = "--preparar";

const ERROR_FILE_NOT_FOUND: HRESULT = HRESULT(0x8007_0002_u32 as i32);

/// 当前进程是否由计划任务以 `--preparar` 单独启动。
pub fn is_prepare_task() -> bool {
    let mut args = std::env::args_os().skip(1);
    args.next().is_some_and(|arg| arg == PREPARE_ARG) && args.next().is_none()
}

/// 创建或删除计划任务。注册计划任务需要在独立线程初始化 COM，避免影响窗口线程。
pub fn set_enabled(enabled: bool) -> bool {
    std::thread::spawn(move || {
        if enabled {
            create_task()
        } else {
            delete_task()
        }
    })
    .join()
    .is_ok_and(|result| result.is_ok())
}

fn create_task() -> Result<()> {
    let program = std::env::current_exe().map_err(|_| Error::empty())?;
    let program = program.to_str().ok_or_else(Error::empty)?;
    let user = format!("{}\\{}", env_var("USERDOMAIN")?, current_user()?);
    let xml = BSTR::from(build_task_xml(program, &user));
    let (name, empty) = (task_name()?, VARIANT::default());
    let (flags, logon_type) = (TASK_CREATE_OR_UPDATE.0, TASK_LOGON_INTERACTIVE_TOKEN);
    unsafe {
        task_folder()?.RegisterTask(&name, &xml, flags, &empty, &empty, logon_type, &empty)
    }
    .map(|_| ())
}

fn delete_task() -> Result<()> {
    match unsafe { task_folder()?.DeleteTask(&task_name()?, 0) } {
        Err(error) if error.code() == ERROR_FILE_NOT_FOUND => Ok(()),
        result => result,
    }
}

fn task_folder() -> Result<ITaskFolder> {
    let empty = VARIANT::default();
    unsafe {
        let service: ITaskService = dinamico::create_component(&TaskScheduler)?;
        service.Connect(&empty, &empty, &empty, &empty)?;
        service.GetFolder(&BSTR::from("\\"))
    }
}

/// 计划任务按整台电脑共享，因此把用户名放进任务名，避免多用户互相覆盖。
/// 卸载程序使用相同的命名规则删除任务。
fn task_name() -> Result<BSTR> {
    Ok(BSTR::from(format!("Zas {}", current_user()?)))
}

fn current_user() -> Result<String> {
    env_var("USERNAME")
}

fn env_var(name: &str) -> Result<String> {
    std::env::var(name).map_err(|_| Error::empty())
}

fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// 事件 2000 表示 Defender 完成更新，事件 5007 且服务启动状态归零表示 Defender 服务启动完成。
/// 延迟 10 秒，等待 Defender 真正结束扫描状态初始化。
fn build_task_xml(program: &str, user: &str) -> String {
    let (program, user) = (escape_xml(program), escape_xml(user));
    let event_query = escape_xml(
        "<QueryList><Query><Select Path=\"Microsoft-Windows-Windows Defender/Operational\">\
         *[System[EventID=2000]] or *[System[EventID=5007] and \
         EventData[Data='Default\\ServiceStartStates = 0x0']]</Select></Query></QueryList>",
    );
    let description = escape_xml(crate::idioma::textos().prepare_task_description);
    format!(
        "<Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\
         <RegistrationInfo><Author>Zas</Author><Description>{description}</Description></RegistrationInfo>\
         <Triggers>\
         <LogonTrigger><UserId>{user}</UserId></LogonTrigger>\
         <EventTrigger><Subscription>{event_query}</Subscription><Delay>PT10S</Delay></EventTrigger>\
         </Triggers>\
         <Principals><Principal id=\"A\"><UserId>{user}</UserId>\
         <LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>\
         <Settings><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\
         <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\
         <ExecutionTimeLimit>PT1M</ExecutionTimeLimit></Settings>\
         <Actions Context=\"A\"><Exec><Command>{program}</Command>\
         <Arguments>{arg}</Arguments></Exec></Actions>\
         </Task>",
        arg = escape_xml(PREPARE_ARG),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_xml_special_characters() {
        assert_eq!(escape_xml("a&b<c>d"), "a&amp;b&lt;c&gt;d");
        assert_eq!(escape_xml("普通路径\\zas.exe"), "普通路径\\zas.exe");
    }
}
