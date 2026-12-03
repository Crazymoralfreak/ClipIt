//! Text recognition through the Vision framework.

use clipit_core::{Error, Result};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2::AnyThread;
use objc2_foundation::{NSArray, NSData, NSDictionary, NSString};
use objc2_vision::{
    VNImageOption, VNImageRequestHandler, VNRecognizeTextRequest, VNRequest,
    VNRequestTextRecognitionLevel,
};

/// The first bytes of every PNG file.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

pub(crate) fn languages() -> Vec<String> {
    autoreleasepool(|_| {
        let request = VNRecognizeTextRequest::new();
        // SAFETY: the request was just made and nothing else uses it.
        unsafe { request.supportedRecognitionLanguagesAndReturnError() }
            .map_or_default(|tags| tags.to_vec().iter().map(ToString::to_string).collect())
    })
}

pub(crate) fn recognize(png: &[u8], language: Option<&str>) -> Result<String> {
    if !png.starts_with(&PNG_SIGNATURE) {
        return Err(Error::new("badImage").detail("not a PNG file"));
    }
    autoreleasepool(|_| {
        let request = VNRecognizeTextRequest::new();
        request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
        request.setUsesLanguageCorrection(true);
        match language {
            Some(tag) => {
                let tags: Retained<NSArray<NSString>> =
                    NSArray::from_retained_slice(&[NSString::from_str(tag)]);
                request.setRecognitionLanguages(&tags);
            }
            // Without a language the system finds the script itself.
            None => request.setAutomaticallyDetectsLanguage(true),
        }

        let handler = VNImageRequestHandler::initWithData_options(
            VNImageRequestHandler::alloc(),
            &NSData::with_bytes(png),
            &NSDictionary::<VNImageOption, AnyObject>::new(),
        );
        let base: &VNRequest = request.as_ref();
        handler
            .performRequests_error(&NSArray::from_slice(&[base]))
            .map_err(|error| Error::new("ocrFailed").detail(error.localizedDescription()))?;

        let lines: Vec<String> = request.results().map_or_default(|found| {
            found
                .to_vec()
                .iter()
                .filter_map(|observation| {
                    observation
                        .topCandidates(1)
                        .to_vec()
                        .first()
                        .map(|best| best.string().to_string())
                })
                .collect()
        });
        Ok(lines.join("\n"))
    })
}
