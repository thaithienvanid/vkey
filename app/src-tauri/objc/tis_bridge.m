#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <CoreServices/CoreServices.h>
#import <Foundation/Foundation.h>

static NSString *const kVKeyBundleId = @"dev.vkey.inputmethod.vkey";
static NSString *const kVKeyModeVi = @"dev.vkey.inputmethod.vkey.vi";

/// Carbon HIToolbox (`TIS*`) and AppKit (`NSWorkspace`) APIs must execute on the main thread.
static void vkey_run_on_main_sync(dispatch_block_t block) {
    if ([NSThread isMainThread]) {
        block();
    } else {
        dispatch_sync(dispatch_get_main_queue(), block);
    }
}

static void vkey_tis_pump_runloop(CFTimeInterval seconds) {
    CFRunLoopRunInMode(kCFRunLoopDefaultMode, seconds, false);
}

static BOOL vkey_tis_flag(TISInputSourceRef src, CFStringRef key) {
    CFBooleanRef value = (CFBooleanRef)TISGetInputSourceProperty(src, key);
    return value != NULL && CFBooleanGetValue(value);
}

/// Look up one input source of VKey. `flag`, if given, must also be set. With `installed`, sources
/// that the user has not added count too.
static BOOL vkey_tis_has(NSString *sourceId, BOOL installed, CFStringRef flag) {
    BOOL found = NO;
    NSDictionary *filter = @{ (__bridge NSString *)kTISPropertyInputSourceID: sourceId };
    CFArrayRef list = TISCreateInputSourceList((__bridge CFDictionaryRef)filter, installed);
    if (list != NULL) {
        for (CFIndex i = 0; i < CFArrayGetCount(list) && !found; i++) {
            TISInputSourceRef src = (TISInputSourceRef)CFArrayGetValueAtIndex(list, i);
            found = flag == NULL || vkey_tis_flag(src, flag);
        }
        CFRelease(list);
    }
    return found;
}

static BOOL vkey_tis_is_registered(void) {
    return vkey_tis_has(kVKeyModeVi, YES, NULL);
}

/// Whether the user can switch to VKey. The mode's own IsEnabled says nothing: it is true as soon
/// as the bundle is registered, because Info.plist turns the mode on by default. What counts is
/// that the input method it belongs to is on, and that the mode is among the added sources.
static BOOL vkey_tis_is_enabled(void) {
    return vkey_tis_has(kVKeyBundleId, YES, kTISPropertyInputSourceIsEnabled) &&
           vkey_tis_has(kVKeyModeVi, NO, NULL);
}

static BOOL vkey_tis_enable_by_id(NSString *sourceId) {
    BOOL ok = NO;
    NSDictionary *filter = @{ (__bridge NSString *)kTISPropertyInputSourceID: sourceId };
    CFArrayRef list = TISCreateInputSourceList((__bridge CFDictionaryRef)filter, true);
    if (list != NULL) {
        if (CFArrayGetCount(list) > 0) {
            TISInputSourceRef src = (TISInputSourceRef)CFArrayGetValueAtIndex(list, 0);
            ok = (TISEnableInputSource(src) == noErr);
        }
        CFRelease(list);
    }
    return ok;
}

static BOOL vkey_tis_select_by_id(NSString *sourceId) {
    BOOL selected = NO;
    NSDictionary *filter = @{ (__bridge NSString *)kTISPropertyInputSourceID: sourceId };
    // Always fetch a fresh enabled TISInputSourceRef; TISInputSourceRef caches IsEnabled at
    // creation time and TISSelectInputSource returns paramErr (-50) on a pre-enable snapshot.
    CFArrayRef list = TISCreateInputSourceList((__bridge CFDictionaryRef)filter, false);
    if (list != NULL) {
        if (CFArrayGetCount(list) > 0) {
            TISInputSourceRef src = (TISInputSourceRef)CFArrayGetValueAtIndex(list, 0);
            selected = (TISSelectInputSource(src) == noErr);
        }
        CFRelease(list);
    }
    return selected;
}

int vkey_tis_register(const char *app_path) {
    if (app_path == NULL) return -1;
    NSString *path = [NSString stringWithUTF8String:app_path];
    __block OSStatus status = -1;
    vkey_run_on_main_sync(^{
        @autoreleasepool {
            NSURL *url = [NSURL fileURLWithPath:path];
            // LaunchServices first, so that macOS finds the bundle under its new path.
            LSRegisterURL((__bridge CFURLRef)url, true);
            status = TISRegisterInputSource((__bridge CFURLRef)url);
        }
    });
    return (int)status;
}

/// Ask macOS to add VKey to the user's input sources: the input method itself, then its mode.
/// Recent versions ask the user first, or answer noErr and do nothing, so the result is not
/// returned; look at the status instead.
void vkey_tis_enable(void) {
    vkey_run_on_main_sync(^{
        @autoreleasepool {
            vkey_tis_enable_by_id(kVKeyBundleId);
            vkey_tis_pump_runloop(0.05);
            vkey_tis_enable_by_id(kVKeyModeVi);
        }
    });
}

int vkey_tis_select(const char *source_id) {
    if (source_id == NULL) return 0;
    NSString *sourceId = [NSString stringWithUTF8String:source_id];
    __block BOOL selected = NO;
    vkey_run_on_main_sync(^{
        @autoreleasepool {
            selected = vkey_tis_select_by_id(sourceId);
            vkey_tis_pump_runloop(0.02);
        }
    });
    return selected ? 1 : 0;
}

int vkey_tis_select_vi(void) {
    return vkey_tis_select(kVKeyModeVi.UTF8String);
}

/// Select the keyboard that macOS itself falls back to, such as ABC.
void vkey_tis_select_ascii(void) {
    vkey_run_on_main_sync(^{
        @autoreleasepool {
            TISInputSourceRef src = TISCopyCurrentASCIICapableKeyboardInputSource();
            if (src == NULL) return;
            TISSelectInputSource(src);
            CFRelease(src);
            vkey_tis_pump_runloop(0.02);
        }
    });
}

/// The ID of the selected input source, to be freed with `vkey_tis_free_string`, or null.
char *vkey_tis_current_source(void) {
    __block char *result = NULL;
    vkey_run_on_main_sync(^{
        @autoreleasepool {
            TISInputSourceRef src = TISCopyCurrentKeyboardInputSource();
            if (src == NULL) return;
            CFStringRef sid = (CFStringRef)TISGetInputSourceProperty(src, kTISPropertyInputSourceID);
            const char *utf8 = ((__bridge NSString *)sid).UTF8String;
            if (utf8 != NULL) result = strdup(utf8);
            CFRelease(src);
        }
    });
    return result;
}

void vkey_tis_disable_all(void) {
    vkey_run_on_main_sync(^{
        @autoreleasepool {
            // Disable child modes first, pump the runloop, then disable the parent source on a fresh list.
            CFArrayRef sources = TISCreateInputSourceList(NULL, true);
            if (sources != NULL) {
                CFIndex count = CFArrayGetCount(sources);
                for (CFIndex i = 0; i < count; i++) {
                    TISInputSourceRef src = (TISInputSourceRef)CFArrayGetValueAtIndex(sources, i);
                    CFStringRef bid = (CFStringRef)TISGetInputSourceProperty(src, kTISPropertyBundleID);
                    CFStringRef sid = (CFStringRef)TISGetInputSourceProperty(src, kTISPropertyInputSourceID);
                    if (bid != NULL && [(__bridge NSString *)bid isEqualToString:kVKeyBundleId] &&
                        sid != NULL && ![(__bridge NSString *)sid isEqualToString:kVKeyBundleId]) {
                        TISDisableInputSource(src);
                    }
                }
                CFRelease(sources);
            }
            vkey_tis_pump_runloop(0.05);

            NSDictionary *filter = @{ (__bridge NSString *)kTISPropertyInputSourceID: kVKeyBundleId };
            CFArrayRef parents = TISCreateInputSourceList((__bridge CFDictionaryRef)filter, true);
            if (parents != NULL) {
                for (CFIndex i = 0; i < CFArrayGetCount(parents); i++) {
                    TISInputSourceRef src = (TISInputSourceRef)CFArrayGetValueAtIndex(parents, i);
                    TISDisableInputSource(src);
                }
                CFRelease(parents);
            }
            vkey_tis_pump_runloop(0.05);
        }
    });
}

static BOOL vkey_is_conflicting_hook_app(NSRunningApplication *app) {
    NSString *bid = (app.bundleIdentifier ?: @"").lowercaseString;
    NSString *name = [[(app.localizedName ?: @"").precomposedStringWithCanonicalMapping stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]] lowercaseString];

    // Match known CGEventTap Vietnamese IME bundle IDs or exact app names (avoids substring false positives).
    NSSet<NSString *> *exactNames = [NSSet setWithArray:@[
        @"openkey", @"evkey", @"evkeymac", @"gotiengviet", @"gõ tiếng việt", @"xkey", @"unikey",
        @"gonhanh", @"gõ nhanh", @"phtv",
    ]];
    if ([exactNames containsObject:name]) {
        return YES;
    }
    NSArray<NSString *> *bundleSuffixes = @[
        @".openkey", @".evkey", @".gotiengviet", @".xkey", @".unikey", @".gonhanh", @".phtv",
    ];
    for (NSString *suffix in bundleSuffixes) {
        if ([bid hasSuffix:suffix]) {
            return YES;
        }
    }
    return NO;
}

void vkey_tis_query_status(int *out_registered, int *out_enabled, int *out_selected) {
    __block int reg_val = 0;
    __block int en_val = 0;
    __block int sel_val = 0;
    vkey_run_on_main_sync(^{
        @autoreleasepool {
            // Pure read-only status query: never call TISEnableInputSource here, because macOS 26
            // activates Keyboard Settings whenever TISEnableInputSource targets a disabled
            // third-party input source, causing an infinite focus loop on every window focus event.
            reg_val = vkey_tis_is_registered();
            en_val = vkey_tis_is_enabled();
            sel_val = en_val && vkey_tis_has(kVKeyModeVi, NO, kTISPropertyInputSourceIsSelected);
        }
    });
    if (out_registered) *out_registered = reg_val;
    if (out_enabled) *out_enabled = en_val;
    if (out_selected) *out_selected = sel_val;
}

/// `list` as JSON text for the caller to free. `strdup` must never see the null of a failure.
static char *vkey_copy_json(NSArray *list) {
    NSData *data = [NSJSONSerialization dataWithJSONObject:list options:0 error:nil];
    NSString *json = data ? [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding] : nil;
    return strdup(json.UTF8String ?: "[]");
}

char *vkey_list_conflicting_apps_json(void) {
    __block char *json = NULL;
    vkey_run_on_main_sync(^{
        @autoreleasepool {
            NSMutableArray<NSString *> *names = [NSMutableArray array];
            for (NSRunningApplication *app in [[NSWorkspace sharedWorkspace] runningApplications]) {
                if (!vkey_is_conflicting_hook_app(app)) continue;
                NSString *name = app.localizedName ?: app.bundleIdentifier ?: @"Vietnamese IME";
                if (![names containsObject:name]) [names addObject:name];
            }
            json = vkey_copy_json(names);
        }
    });
    return json;
}

int vkey_quit_conflicting_apps(void) {
    __block int count = 0;
    vkey_run_on_main_sync(^{
        @autoreleasepool {
            for (NSRunningApplication *app in [[NSWorkspace sharedWorkspace] runningApplications]) {
                // Graceful terminate first so the app can save its own settings cleanly.
                if (vkey_is_conflicting_hook_app(app) && [app terminate]) count++;
            }
        }
    });
    return count;
}

char *vkey_list_running_apps_json(void) {
    __block char *json = NULL;
    vkey_run_on_main_sync(^{
        @autoreleasepool {
            NSMutableArray<NSDictionary *> *items = [NSMutableArray array];
            NSMutableSet<NSString *> *seen = [NSMutableSet set];
            for (NSRunningApplication *app in [[NSWorkspace sharedWorkspace] runningApplications]) {
                if (app.activationPolicy != NSApplicationActivationPolicyRegular) continue;
                NSString *bid = app.bundleIdentifier;
                NSString *name = app.localizedName ?: bid;
                if (bid.length == 0 || [seen containsObject:bid]) continue;
                [seen addObject:bid];
                [items addObject:@{@"bundle_id": bid, @"name": name}];
            }
            [items sortUsingComparator:^NSComparisonResult(NSDictionary *a, NSDictionary *b) {
                return [a[@"name"] localizedCaseInsensitiveCompare:b[@"name"]];
            }];
            json = vkey_copy_json(items);
        }
    });
    return json;
}

void vkey_open_input_sources_settings(void) {
    vkey_run_on_main_sync(^{
        @autoreleasepool {
            NSURL *url = [NSURL URLWithString:@"x-apple.systempreferences:com.apple.Keyboard-Settings.extension"];
            if (url) {
                [[NSWorkspace sharedWorkspace] openURL:url];
            }
        }
    });
}

void vkey_open_url(const char *url_str) {
    if (url_str == NULL) return;
    NSString *s = [NSString stringWithUTF8String:url_str];
    if (![s hasPrefix:@"https://"]) return;
    vkey_run_on_main_sync(^{
        @autoreleasepool {
            NSURL *url = [NSURL URLWithString:s];
            if (url) {
                [[NSWorkspace sharedWorkspace] openURL:url];
            }
        }
    });
}

int vkey_system_language_is_vi(void) {
    @autoreleasepool {
        NSString *preferred = [[NSLocale preferredLanguages] firstObject] ?: @"en";
        return [preferred hasPrefix:@"vi"] ? 1 : 0;
    }
}

void vkey_tis_free_string(char *ptr) {
    if (ptr != NULL) {
        free(ptr);
    }
}
