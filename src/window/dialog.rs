//! Окно Windows "Открыть файл".

use dualmode::lang::t;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
use windows::core::{HSTRING, PCWSTR, Result, w};

/// Имя выбранного exe без пути; `None` - передумал.
pub fn exe() -> Option<String> {
    let title = HSTRING::from(t("Program or game", "Программа или игра"));
    let kind = HSTRING::from(t("Programs (*.exe)", "Программы (*.exe)"));
    let ask = || -> Result<String> {
        unsafe {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetTitle(&title)?;
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(kind.as_ptr()), pszSpec: w!("*.exe") }])?;
            dialog.Show(Some(GetActiveWindow()))?;
            let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let text = path.to_string();
            CoTaskMemFree(Some(path.0.cast()));
            Ok(text?)
        }
    };
    ask().ok()?.rsplit('\\').next().map(Into::into)
}
