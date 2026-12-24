use crate::{Job, Paper, Place, Printer, PrinterSetup, Sheet, Sides};
use std::path::Path;
use windows::Data::Pdf::PdfDocument;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows::Win32::Foundation::{HMODULE, HWND, POINT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_COLOR_F, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_COLOR_SPACE_SRGB,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_PRINT_CONTROL_PROPERTIES, D2D1_PRINT_FONT_SUBSET_MODE_DEFAULT, D2D1CreateDevice,
    ID2D1Device,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::Graphics::Printing::PrintTicket::{
    EPrintTicketScope, PTCloseProvider, PTConvertDevModeToPrintTicket, PTOpenProvider, kPTJobScope,
    kPTPageScope,
};
use windows::Win32::Graphics::Printing::{
    ClosePrinter, DocumentPropertiesW, EnumPrintersW, GetDefaultPrinterW, OpenPrinterW,
    PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL, PRINTER_HANDLE, PRINTER_INFO_4W,
};
use windows::Win32::Storage::Xps::Printing::{
    IPrintDocumentPackageTargetFactory, PrintDocumentPackageTargetFactory,
};
use windows::Win32::Storage::Xps::*;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoCreateInstance,
    CoInitializeEx, CoUninitialize, IStream, STGM_CREATE, STGM_READWRITE, STREAM_SEEK_SET,
};
use windows::Win32::System::WinRT::Pdf::{
    IPdfRendererNative, PDF_RENDER_PARAMS, PdfCreateRenderer,
};
use windows::Win32::UI::Shell::{SHCreateMemStream, SHCreateStreamOnFileEx};
use windows::core::{Error, HSTRING, Interface, PCWSTR, PWSTR, Result};
use windows_numerics::Matrix3x2;

const DIPS_PER_MM: f32 = 96.0 / 25.4;
/// Pages are drawn this many times larger and reduced by the printer: otherwise their pictures
/// would have the detail of a screen.
const DETAIL: f32 = 4.0;
const IDOK: i32 = 1;
/// Detail of the pages that share a sheet, which are sent as pictures. Windows mixes up the fonts
/// of two pages drawn on the same sheet and leaves text out.
const SHARED_DPI: f32 = 600.0;

/// Run in a thread of its own: talking to a printer needs a set up that the window does not have.
fn apart<T: Send>(
    mode: COINIT,
    run: impl FnOnce() -> Result<T> + Send,
) -> std::result::Result<T, String> {
    let work = || {
        // SAFETY: paired with the call below, after everything of `run` has been released
        unsafe { CoInitializeEx(None, mode) }.ok()?;
        let result = run();
        // SAFETY: the call above succeeded in this same thread
        unsafe { CoUninitialize() };
        result
    };
    std::thread::scope(|s| s.spawn(work).join())
        .map_err(|_| "The printer stopped unexpectedly".to_string())?
        .map_err(describe)
}

fn describe(e: Error) -> String {
    match e.code().0 as u32 {
        // ERROR_CANCELLED, ERROR_PRINT_CANCELLED, E_ABORT
        0x8007_04C7 | 0x8007_003F | 0x8000_4004 => "Printing was cancelled".into(),
        // ERROR_INVALID_PRINTER_NAME, RPC_S_SERVER_UNAVAILABLE
        0x8007_0709 | 0x8007_06BA => "The printer does not answer".into(),
        _ => format!("The printer reported an error: {}", e.message()),
    }
}

fn text(wide: &[u16]) -> String {
    let end = wide.iter().position(|c| *c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

pub fn printers() -> std::result::Result<Vec<Printer>, String> {
    apart(COINIT_MULTITHREADED, || {
        // SAFETY: Windows tells the size it needs and the buffer has at least that size. The
        // names point inside it and are read while it lives.
        unsafe {
            let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
            let (mut needed, mut count) = (0, 0);
            let _ = EnumPrintersW(flags, None, 4, None, &mut needed, &mut count);
            if needed == 0 {
                return Ok(Vec::new());
            }
            let mut room = vec![0u64; (needed as usize).div_ceil(8)];
            let bytes = std::slice::from_raw_parts_mut(room.as_mut_ptr().cast(), room.len() * 8);
            EnumPrintersW(flags, None, 4, Some(bytes), &mut needed, &mut count)?;
            let list: &[PRINTER_INFO_4W] =
                std::slice::from_raw_parts(room.as_ptr().cast(), count as usize);

            let mut size = 0;
            let _ = GetDefaultPrinterW(None, &mut size);
            let mut default = vec![0u16; size as usize + 1];
            let found = GetDefaultPrinterW(Some(PWSTR(default.as_mut_ptr())), &mut size).as_bool();
            let default = if found { text(&default) } else { String::new() };

            let mut printers: Vec<Printer> = list
                .iter()
                .filter_map(|p| p.pPrinterName.to_string().ok())
                .map(|name| Printer {
                    is_default: name == default,
                    name,
                })
                .collect();
            printers.sort_by_key(|p| (!p.is_default, p.name.to_lowercase()));
            Ok(printers)
        }
    })
}

/// Settings of a printer. Its driver keeps more data after the known part.
struct Settings(Vec<u64>);

impl Settings {
    fn mode(&self) -> &DEVMODEW {
        // SAFETY: `new` checks that there is room for it, and u64 is aligned enough
        unsafe { &*self.0.as_ptr().cast() }
    }

    fn mode_mut(&mut self) -> &mut DEVMODEW {
        // SAFETY: as above
        unsafe { &mut *self.0.as_mut_ptr().cast() }
    }

    fn page(&self) -> DEVMODEW_0_0 {
        // SAFETY: printers use this part of the union, and any bits are valid numbers
        unsafe { self.mode().Anonymous1.Anonymous1 }
    }

    fn size(&self) -> usize {
        self.mode().dmSize as usize + self.mode().dmDriverExtra as usize
    }

    fn to_bytes(&self) -> Vec<u8> {
        let all = self.0.iter().flat_map(|n| n.to_ne_bytes());
        all.take(self.size()).collect()
    }

    /// `None` if they are not complete or are from another driver.
    fn from_bytes(bytes: &[u8], like: &Settings) -> Option<Self> {
        if bytes.len() != like.size() {
            return None;
        }
        let mut room = vec![0u64; like.0.len()];
        for (slot, chunk) in room.iter_mut().zip(bytes.chunks(8)) {
            let mut eight = [0; 8];
            eight[..chunk.len()].copy_from_slice(chunk);
            *slot = u64::from_ne_bytes(eight);
        }
        let own = Self(room);
        let (a, b) = (own.mode(), like.mode());
        let same = a.dmSize == b.dmSize
            && a.dmDriverExtra == b.dmDriverExtra
            && a.dmDriverVersion == b.dmDriverVersion
            && a.dmDeviceName == b.dmDeviceName;
        same.then_some(own)
    }

    fn set_paper(&mut self, id: i16) {
        let mode = self.mode_mut();
        mode.Anonymous1.Anonymous1.dmPaperSize = id;
        mode.dmFields |= DM_PAPERSIZE;
        // A custom length left from before would win over the paper
        mode.dmFields &= !(DM_PAPERLENGTH | DM_PAPERWIDTH);
    }

    fn set_landscape(&mut self, landscape: bool) {
        let mode = self.mode_mut();
        let value = if landscape {
            DMORIENT_LANDSCAPE
        } else {
            DMORIENT_PORTRAIT
        };
        mode.Anonymous1.Anonymous1.dmOrientation = value as i16;
        mode.dmFields |= DM_ORIENTATION;
    }
}

struct Device {
    handle: PRINTER_HANDLE,
    name: HSTRING,
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: opened by `open` and closed only here
        unsafe {
            let _ = ClosePrinter(self.handle);
        }
    }
}

impl Device {
    fn open(name: &str) -> Result<Self> {
        let name = HSTRING::from(name);
        let mut handle = PRINTER_HANDLE::default();
        // SAFETY: both pointers live during the call
        unsafe { OpenPrinterW(&name, &mut handle, None)? };
        Ok(Self { handle, name })
    }

    /// Settings of this printer, starting from `saved` if they are its own.
    fn settings(&self, saved: &[u8]) -> Result<Settings> {
        // SAFETY: with no buffers it only answers the size it needs
        let size = unsafe { DocumentPropertiesW(None, self.handle, &self.name, None, None, 0) };
        let size = usize::try_from(size).map_err(|_| Error::from_thread())?;
        let mut own = Settings(vec![0; size.max(size_of::<DEVMODEW>()).div_ceil(8)]);
        self.exchange(None, &mut own, false, None)?;
        if let Some(mut saved) = Settings::from_bytes(saved, &own) {
            self.check(&mut saved)?;
            return Ok(saved);
        }
        Ok(own)
    }

    /// Let the driver correct what does not go together.
    fn check(&self, settings: &mut Settings) -> Result<()> {
        let asked = Settings(settings.0.clone());
        self.exchange(Some(&asked), settings, false, None)?;
        Ok(())
    }

    /// Returns `false` if the user cancelled the dialog.
    fn exchange(
        &self,
        input: Option<&Settings>,
        output: &mut Settings,
        ask: bool,
        window: Option<HWND>,
    ) -> Result<bool> {
        let mut mode = DM_OUT_BUFFER.0;
        if input.is_some() {
            mode |= DM_IN_BUFFER.0;
        }
        if ask {
            mode |= DM_IN_PROMPT.0;
        }
        let input = input.map(|i| std::ptr::from_ref(i.mode()));
        let output = output.0.as_mut_ptr().cast();
        // SAFETY: `output` has the size this driver asked for, and `input` came from it
        let answer = unsafe {
            DocumentPropertiesW(window, self.handle, &self.name, Some(output), input, mode)
        };
        if answer < 0 {
            return Err(Error::from_thread());
        }
        Ok(answer == IDOK)
    }

    fn number(&self, what: PRINTER_DEVICE_CAPABILITIES) -> i32 {
        // SAFETY: these questions are answered in the returned number, without a buffer
        unsafe { DeviceCapabilitiesW(&self.name, PCWSTR::null(), what, None, None) }
    }

    /// `per` values of type `T` for each paper.
    fn list<T: Clone + Default>(&self, what: PRINTER_DEVICE_CAPABILITIES, per: usize) -> Vec<T> {
        let count = self.number(what).max(0) as usize;
        if count == 0 {
            return Vec::new();
        }
        // Some drivers answer a longer list the second time
        let mut out = vec![T::default(); (count + 16) * per];
        let room = PWSTR(out.as_mut_ptr().cast());
        // SAFETY: there is room for more than the driver said, of the documented type
        let got =
            unsafe { DeviceCapabilitiesW(&self.name, PCWSTR::null(), what, Some(room), None) };
        out.truncate(got.clamp(0, count as i32) as usize * per);
        out
    }

    fn papers(&self) -> Vec<Paper> {
        let ids: Vec<i16> = self.list(DC_PAPERS, 1);
        let names: Vec<u16> = self.list(DC_PAPERNAMES, 64);
        let sizes: Vec<POINT> = self.list(DC_PAPERSIZE, 1);
        let all = ids.iter().zip(names.chunks(64)).zip(&sizes);
        all.map(|((id, name), size)| Paper {
            id: *id,
            name: text(name),
            width: size.x as f32 / 10.0,
            height: size.y as f32 / 10.0,
        })
        .filter(|p| p.width > 0.0 && p.height > 0.0)
        .collect()
    }

    fn margins(&self, settings: &Settings) -> [f32; 4] {
        // SAFETY: the context is only asked for numbers and is deleted here
        unsafe {
            let dc = CreateICW(
                PCWSTR::null(),
                &self.name,
                PCWSTR::null(),
                Some(settings.mode()),
            );
            if dc.is_invalid() {
                return [0.0; 4];
            }
            let ask = |what| GetDeviceCaps(Some(dc), what) as f32;
            let mm = |dots: f32, dpi| (dots / ask(dpi).max(1.0) * 25.4).max(0.0);
            let (left, top) = (ask(PHYSICALOFFSETX), ask(PHYSICALOFFSETY));
            let right = ask(PHYSICALWIDTH) - left - ask(HORZRES);
            let bottom = ask(PHYSICALHEIGHT) - top - ask(VERTRES);
            let out = [
                mm(left, LOGPIXELSX),
                mm(top, LOGPIXELSY),
                mm(right, LOGPIXELSX),
                mm(bottom, LOGPIXELSY),
            ];
            let _ = DeleteDC(dc);
            out
        }
    }
}

/// `settings` are those of [`PrinterSetup`] or of [`settings_dialog`]; empty for the usual ones.
pub fn printer_setup(
    printer: &str,
    paper: Option<i16>,
    settings: &[u8],
) -> std::result::Result<PrinterSetup, String> {
    apart(COINIT_MULTITHREADED, || {
        let device = Device::open(printer)?;
        let mut settings = device.settings(settings)?;
        let papers = device.papers();
        if let Some(id) = paper.filter(|id| papers.iter().any(|p| p.id == *id)) {
            settings.set_paper(id);
            device.check(&mut settings)?;
        }
        let own = settings.page().dmPaperSize;
        let known = papers.iter().find(|p| p.id == own).or(papers.first());
        let paper = known.map_or(own, |p| p.id);
        settings.set_paper(paper);
        settings.set_landscape(false);
        let mode = settings.mode();
        Ok(PrinterSetup {
            paper,
            has_color: device.number(DC_COLORDEVICE) == 1,
            color: mode.dmColor != DMCOLOR_MONOCHROME,
            has_two_sides: device.number(DC_DUPLEX) == 1,
            sides: match mode.dmDuplex {
                DMDUP_VERTICAL => Sides::LongEdge,
                DMDUP_HORIZONTAL => Sides::ShortEdge,
                _ => Sides::One,
            },
            copies: settings.page().dmCopies.max(1) as u32,
            max_copies: device.number(DC_COPIES).clamp(1, 999) as u32,
            margins: device.margins(&settings),
            settings: settings.to_bytes(),
            papers,
        })
    })
}

/// Show the window of the printer itself, for what only it knows: tray, quality, PIN…
/// Returns `None` if the user cancels.
pub fn settings_dialog(
    printer: &str,
    settings: &[u8],
    window: isize,
) -> std::result::Result<Option<Vec<u8>>, String> {
    apart(COINIT_APARTMENTTHREADED, || {
        let device = Device::open(printer)?;
        let mut settings = device.settings(settings)?;
        let before = Settings(settings.0.clone());
        let window = Some(HWND(window as *mut _));
        let accepted = device.exchange(Some(&before), &mut settings, true, window)?;
        Ok(accepted.then(|| settings.to_bytes()))
    })
}

fn open_document(path: &Path) -> Result<PdfDocument> {
    let bytes = std::fs::read(path)?;
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(&bytes)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    PdfDocument::LoadFromStreamAsync(&stream)?.join()
}

/// Size of each page as it is seen, in millimeters.
pub fn page_sizes(path: &Path) -> std::result::Result<Vec<(f32, f32)>, String> {
    apart(COINIT_MULTITHREADED, || {
        let document = open_document(path)?;
        (0..document.PageCount()?)
            .map(|i| {
                let size = document.GetPage(i)?.Size()?;
                Ok((size.Width / DIPS_PER_MM, size.Height / DIPS_PER_MM))
            })
            .collect()
    })
}

fn ticket(printer: &HSTRING, settings: &Settings, scope: EPrintTicketScope) -> Result<IStream> {
    // SAFETY: the provider is closed here and the settings have the size they declare
    unsafe {
        let stream = SHCreateMemStream(None).ok_or_else(Error::from_thread)?;
        let provider = PTOpenProvider(printer, 1)?;
        let mode = settings.0.as_ptr().cast();
        let size = settings.size() as u32;
        let done = PTConvertDevModeToPrintTicket(provider, size, mode, scope, &stream);
        let _ = PTCloseProvider(provider);
        done?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        Ok(stream)
    }
}

fn drawing_device() -> Result<(ID2D1Device, IPdfRendererNative)> {
    let mut last = Error::empty();
    // Without a graphics card, Windows draws with the processor
    for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        let mut device: Option<ID3D11Device> = None;
        // SAFETY: the only pointer given is that of `device`
        let made = unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )
        };
        match (made, device) {
            (Ok(()), Some(device)) => {
                let dxgi: IDXGIDevice = device.cast()?;
                // SAFETY: both receive a valid device
                return unsafe { Ok((D2D1CreateDevice(&dxgi, None)?, PdfCreateRenderer(&dxgi)?)) };
            }
            (Err(e), _) => last = e,
            _ => {}
        }
    }
    Err(last)
}

const WHITE: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};

fn page_params(width: u32, height: u32) -> PDF_RENDER_PARAMS {
    PDF_RENDER_PARAMS {
        SourceRect: D2D_RECT_F::default(),
        DestinationWidth: width,
        DestinationHeight: height,
        BackgroundColor: D2D_COLOR_F::default(),
        IgnoreHighContrast: true,
    }
}

fn picture_format() -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
        ..Default::default()
    }
}

/// Send the sheets of [`crate::plan`] to the printer.
pub fn print(path: &Path, sheets: &[Sheet], job: &Job) -> std::result::Result<(), String> {
    send(path, sheets, job, None)
}

/// Like [`print`], keeping what the printer would receive in a file. With "Microsoft Print to
/// PDF" it is a PDF, which allows checking the result without paper.
pub fn print_to_file(
    path: &Path,
    sheets: &[Sheet],
    job: &Job,
    output: &Path,
) -> std::result::Result<(), String> {
    send(path, sheets, job, Some(output))
}

fn send(
    path: &Path,
    sheets: &[Sheet],
    job: &Job,
    output: Option<&Path>,
) -> std::result::Result<(), String> {
    if sheets.is_empty() {
        return Err("There are no pages to print".into());
    }
    apart(COINIT_MULTITHREADED, || {
        let device = Device::open(&job.printer)?;
        let mut settings = device.settings(&job.settings)?;
        settings.set_paper(job.paper);
        let landscape = sheets[0].is_landscape();
        settings.set_landscape(landscape);
        let mode = settings.mode_mut();
        mode.Anonymous1.Anonymous1.dmCopies = job.copies.clamp(1, 999) as i16;
        mode.dmCollate = DMCOLLATE_TRUE;
        mode.dmColor = if job.color {
            DMCOLOR_COLOR
        } else {
            DMCOLOR_MONOCHROME
        };
        mode.dmDuplex = match job.sides {
            Sides::One => DMDUP_SIMPLEX,
            Sides::LongEdge => DMDUP_VERTICAL,
            Sides::ShortEdge => DMDUP_HORIZONTAL,
        };
        mode.dmFields |= DM_COPIES | DM_COLLATE | DM_COLOR | DM_DUPLEX;
        device.check(&mut settings)?;

        let document = open_document(path)?;
        let (drawing, renderer) = drawing_device()?;
        // SAFETY: every object is valid, belongs to this thread and outlives its use
        unsafe {
            let output: Option<IStream> = output
                .map(|file| {
                    let file = HSTRING::from(file);
                    let mode = STGM_CREATE | STGM_READWRITE;
                    SHCreateStreamOnFileEx(&file, mode.0, 0x80, true, None)
                })
                .transpose()?;
            let factory: IPrintDocumentPackageTargetFactory = CoCreateInstance(
                &PrintDocumentPackageTargetFactory,
                None,
                CLSCTX_INPROC_SERVER,
            )?;
            let target = factory.CreateDocumentPackageTargetForPrintJob(
                &device.name,
                &HSTRING::from(&job.title),
                output.as_ref(),
                &ticket(&device.name, &settings, kPTJobScope)?,
            )?;
            let imaging: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let how = D2D1_PRINT_CONTROL_PROPERTIES {
                fontSubset: D2D1_PRINT_FONT_SUBSET_MODE_DEFAULT,
                rasterDPI: 300.0,
                colorSpace: D2D1_COLOR_SPACE_SRGB,
            };
            let control = drawing.CreatePrintControl(&imaging, &target, Some(&how))?;
            let context = drawing.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            for sheet in sheets {
                let on_paper = |place: &Place| {
                    let dips = |mm: f32| mm * DIPS_PER_MM;
                    let (x, y) = (dips(place.x), dips(place.y));
                    (x, y, dips(place.width), dips(place.height))
                };
                // Pictures of the pages, if there are several
                let mut pictures = Vec::new();
                if sheet.places.len() > 1 {
                    for place in &sheet.places {
                        let (_, _, w, h) = on_paper(place);
                        let dots =
                            |v: f32| (v * SHARED_DPI / 96.0).ceil().clamp(1.0, 8192.0) as u32;
                        let size = D2D_SIZE_U {
                            width: dots(w),
                            height: dots(h),
                        };
                        let picture = context.CreateBitmap(size, None, 0, &picture_format())?;
                        context.SetTarget(&picture);
                        context.SetTransform(&Matrix3x2::identity());
                        context.BeginDraw();
                        context.Clear(Some(&WHITE));
                        let page = document.GetPage(place.page as u32)?;
                        page.PreparePageAsync()?.join()?;
                        let params = page_params(size.width, size.height);
                        renderer.RenderPageToDeviceContext(&page, &context, Some(&params))?;
                        context.EndDraw(None, None)?;
                        context.SetTarget(None);
                        pictures.push(picture);
                    }
                }
                let commands = context.CreateCommandList()?;
                context.SetTarget(&commands);
                context.BeginDraw();
                for (place, picture) in sheet.places.iter().zip(&pictures) {
                    let (x, y, w, h) = on_paper(place);
                    let area = D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    };
                    let smooth = D2D1_INTERPOLATION_MODE_LINEAR;
                    context.DrawBitmap(picture, Some(&area), 1.0, smooth, None, None);
                }
                if let [place] = &sheet.places[..] {
                    let page = document.GetPage(place.page as u32)?;
                    page.PreparePageAsync()?.join()?;
                    let size = page.Size()?;
                    let big = |v: f32| (v * DETAIL).round().max(1.0);
                    let (w, h) = (big(size.Width), big(size.Height));
                    let (x, y, width, height) = on_paper(place);
                    context.SetTransform(&Matrix3x2 {
                        M11: width / w,
                        M12: 0.0,
                        M21: 0.0,
                        M22: height / h,
                        M31: x,
                        M32: y,
                    });
                    let params = page_params(w as u32, h as u32);
                    renderer.RenderPageToDeviceContext(&page, &context, Some(&params))?;
                    context.SetTransform(&Matrix3x2::identity());
                }
                context.EndDraw(None, None)?;
                context.SetTarget(None);
                commands.Close()?;
                let own_ticket = if sheet.is_landscape() == landscape {
                    None
                } else {
                    settings.set_landscape(!landscape);
                    let own = ticket(&device.name, &settings, kPTPageScope);
                    settings.set_landscape(landscape);
                    Some(own?)
                };
                let size = D2D_SIZE_F {
                    width: sheet.width * DIPS_PER_MM,
                    height: sheet.height * DIPS_PER_MM,
                };
                control.AddPage(&commands, size, own_ticket.as_ref(), None, None)?;
            }
            control.Close()
        }
    })
}
