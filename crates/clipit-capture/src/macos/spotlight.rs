//! The index of Spotlight: adding the entries of the history and removing them.
//!
//! The system answers through a block on a queue of its own. The functions
//! here wait for that answer, so they must not be called from the main
//! thread of the application; the engine calls them from its own.

use std::sync::mpsc;
use std::time::Duration;

use block2::{DynBlock, RcBlock};
use clipit_core::{Error, Result};
use objc2::rc::{autoreleasepool, Retained};
use objc2::AnyThread;
use objc2_core_spotlight::{CSSearchableIndex, CSSearchableItem, CSSearchableItemAttributeSet};
use objc2_foundation::{NSArray, NSError, NSString};

use crate::spotlight::{Item, DOMAIN};

/// How long the system is given to answer.
const TIMEOUT: Duration = Duration::from_secs(20);

/// How much of an entry the list of results shows under its title.
const DESCRIPTION_CHARS: usize = 300;

/// The type of the items: plain text.
const CONTENT_TYPE: &str = "public.plain-text";

/// Starts a request and waits until the system says how it went.
fn wait(start: impl FnOnce(&DynBlock<dyn Fn(*mut NSError)>)) -> Result<()> {
    let (answer, answered) = mpsc::channel::<Option<String>>();
    let done = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: the system passes a valid error or nothing.
        let failure =
            unsafe { error.as_ref() }.map(|error| error.localizedDescription().to_string());
        // Nobody listens after the time ran out.
        let _ = answer.send(failure);
    });
    start(&done);
    match answered.recv_timeout(TIMEOUT) {
        Ok(None) => Ok(()),
        Ok(Some(reason)) => Err(Error::new("osSearchFailed").detail(reason)),
        Err(_) => Err(Error::new("osSearchFailed").detail("the system did not answer")),
    }
}

fn searchable(item: &Item, domain: &NSString) -> Retained<CSSearchableItem> {
    let title = NSString::from_str(&item.title);
    let description: String = item.text.chars().take(DESCRIPTION_CHARS).collect();
    // SAFETY: the calls take strings and get strings; the attribute set is
    // filled before the item is made of it and is not touched afterwards.
    unsafe {
        // The initializer that takes a type object needs one more framework
        // for the same result.
        #[allow(deprecated)]
        let attributes = CSSearchableItemAttributeSet::initWithItemContentType(
            CSSearchableItemAttributeSet::alloc(),
            &NSString::from_str(CONTENT_TYPE),
        );
        attributes.setTitle(Some(&title));
        attributes.setDisplayName(Some(&title));
        attributes.setContentDescription(Some(&NSString::from_str(&description)));
        attributes.setTextContent(Some(&NSString::from_str(&item.text)));
        CSSearchableItem::initWithUniqueIdentifier_domainIdentifier_attributeSet(
            CSSearchableItem::alloc(),
            Some(&NSString::from_str(&item.id)),
            Some(domain),
            &attributes,
        )
    }
}

pub(crate) fn index(items: &[Item]) -> Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    autoreleasepool(|_| {
        let domain = NSString::from_str(DOMAIN);
        let searchable: Vec<Retained<CSSearchableItem>> =
            items.iter().map(|item| searchable(item, &domain)).collect();
        let searchable = NSArray::from_retained_slice(&searchable);
        wait(|done| {
            // SAFETY: the array holds items and the block takes what the
            // system passes to it.
            unsafe {
                CSSearchableIndex::defaultSearchableIndex()
                    .indexSearchableItems_completionHandler(&searchable, Some(done));
            }
        })
    })
}

pub(crate) fn remove(ids: &[String]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    autoreleasepool(|_| {
        let ids: Vec<Retained<NSString>> = ids.iter().map(|id| NSString::from_str(id)).collect();
        let ids = NSArray::from_retained_slice(&ids);
        wait(|done| {
            // SAFETY: the array holds strings and the block takes what the
            // system passes to it.
            unsafe {
                CSSearchableIndex::defaultSearchableIndex()
                    .deleteSearchableItemsWithIdentifiers_completionHandler(&ids, Some(done));
            }
        })
    })
}

pub(crate) fn clear() -> Result<()> {
    autoreleasepool(|_| {
        let domains = NSArray::from_retained_slice(&[NSString::from_str(DOMAIN)]);
        wait(|done| {
            // SAFETY: the array holds strings and the block takes what the
            // system passes to it.
            unsafe {
                CSSearchableIndex::defaultSearchableIndex()
                    .deleteSearchableItemsWithDomainIdentifiers_completionHandler(
                        &domains,
                        Some(done),
                    );
            }
        })
    })
}
