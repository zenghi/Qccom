//! Native Windows taskbar shortcuts for the current executable, including portable installations.
use crate::preview::Mode;
use windows::{
    core::{Interface, Result, GUID, HSTRING},
    Win32::{
        Foundation::PROPERTYKEY,
        System::Com::{StructuredStorage::PROPVARIANT, *},
        UI::Shell::{
            Common::{IObjectArray, IObjectCollection},
            DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
            PropertiesSystem::IPropertyStore,
            SetCurrentProcessExplicitAppUserModelID, ShellLink,
        },
    },
};

fn app_id(mode: Mode) -> HSTRING {
    HSTRING::from(format!("Zenghi.QCCOM.{}", mode.directory()))
}

pub fn identify(mode: Mode) {
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(&app_id(mode));
    }
}

pub fn register() {
    // An unavailable Explorer or a disabled Jump List must never block startup.
    let _ = std::thread::Builder::new().name("taskbar".into()).spawn(|| unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() {
            if let Err(error) = publish() {
                eprintln!("QCCOM taskbar: {error}");
            }
            CoUninitialize();
        }
    });
}

fn publish() -> Result<()> {
    const TITLE: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
        pid: 2,
    };
    let exe = HSTRING::from(std::env::current_exe()?.as_os_str());
    unsafe {
        let tasks: IObjectCollection = CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        for mode in Mode::shortcuts() {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&exe)?;
            link.SetArguments(&HSTRING::from(mode.argument()))?;
            link.SetIconLocation(&exe, 0)?;
            let store: IPropertyStore = link.cast()?;
            store.SetValue(&TITLE, &PROPVARIANT::from(mode.label()))?;
            store.Commit()?;
            tasks.AddObject(&link)?;
        }
        let tasks: IObjectArray = tasks.cast()?;
        let list: ICustomDestinationList = CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        list.SetAppID(&app_id(Mode::Workbench))?;
        let mut slots = 0;
        let _: IObjectArray = list.BeginList(&mut slots)?;
        let result = list.AddUserTasks(&tasks).and_then(|()| list.CommitList());
        if result.is_err() {
            let _ = list.AbortList();
        }
        result
    }
}
