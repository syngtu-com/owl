//! 系统 WebView 的离屏结果。所有平台调用都在创建视图的 UI 线程上执行。
use std::sync::mpsc::Sender;
use wry::WebView;

#[cfg(target_os = "macos")]
pub(super) fn capture(view: &WebView, tx: Sender<Vec<u8>>) -> Option<()> {
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
    use objc2_foundation::{NSDictionary, NSError};
    use wry::WebViewExtMacOS;
    // SAFETY: WebKit 在主线程、回调期间持有 NSImage。只复制位图，不向异步任务传递原生指针。
    let callback = block2::RcBlock::new(move |image: *mut NSImage, error: *mut NSError| unsafe {
        if !error.is_null() {
            return;
        }
        let Some(data) = image
            .as_ref()
            .and_then(|i| i.TIFFRepresentation())
            .and_then(|data| NSBitmapImageRep::imageRepWithData(&data))
            .and_then(|rep| {
                rep.representationUsingType_properties(
                    NSBitmapImageFileType::PNG,
                    &NSDictionary::new(),
                )
            })
        else {
            return;
        };
        let _ = tx.send(data.to_vec());
    });
    // SAFETY: 传入默认配置及签名匹配的堆上 block，WebKit 复制并持有到异步完成。
    unsafe {
        view.webview()
            .takeSnapshotWithConfiguration_completionHandler(None, &callback)
    };
    Some(())
}

#[cfg(target_os = "windows")]
pub(super) fn capture(view: &WebView, tx: Sender<Vec<u8>>) -> Option<()> {
    use webview2_com::{
        CapturePreviewCompletedHandler,
        Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
    };
    use windows::Win32::{
        System::Com::{STREAM_SEEK_END, STREAM_SEEK_SET},
        UI::Shell::SHCreateMemStream,
    };
    use wry::WebViewExtWindows;
    // SAFETY: 仅使用本进程创建的内存流，COM 引用由回调持有。限制读取长度并检查实际返回字节。
    unsafe {
        let stream = SHCreateMemStream(None)?;
        let output = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(move |status| {
            status?;
            let mut size = 0;
            output.Seek(0, STREAM_SEEK_END, Some(&mut size))?;
            if size == 0 || size > 32 * 1024 * 1024 {
                return Ok(());
            }
            output.Seek(0, STREAM_SEEK_SET, None)?;
            let mut bytes = vec![0; size as usize];
            let mut count = 0;
            output
                .Read(bytes.as_mut_ptr().cast(), size as u32, Some(&mut count))
                .ok()?;
            if u64::from(count) == size {
                let _ = tx.send(bytes);
            }
            Ok(())
        }));
        view.webview()
            .CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                &stream,
                &handler,
            )
            .ok()?;
    }
    Some(())
}
