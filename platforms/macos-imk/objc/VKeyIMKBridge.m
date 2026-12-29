#import <AppKit/AppKit.h>
#import <Carbon/Carbon.h>
#import <Foundation/Foundation.h>
#import <InputMethodKit/InputMethodKit.h>
#import <mach/mach.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#import "VKeyIMKBridge.h"

static NSString *const kVKeySettingsBundleId = @"dev.vkey.app";

/// The app as InputMethodKit presents it. Declared as what Apple documents, so that the compiler
/// rejects any other method. Similar ones of `NSTextInputClient` are missing, and asking for one
/// with `respondsToSelector:` only looks as if the app did not answer.
typedef id<NSObject, IMKTextInput> VKeyClient;

// ============================================================================
// Single reused Caret Badge Panel (V / E pill near caret for ~0.6s)
// ============================================================================

/// Screen rectangle of the insertion point, or an empty rect if the client does not know it.
static NSRect vkey_caret_rect(VKeyClient client) {
    NSRect rect = NSZeroRect;
    @try {
        if ([client respondsToSelector:@selector(selectedRange)] &&
            [client respondsToSelector:@selector(firstRectForCharacterRange:actualRange:)]) {
            NSRange sel = [client selectedRange];
            if (sel.location != NSNotFound) {
                rect = [client firstRectForCharacterRange:NSMakeRange(sel.location, 0) actualRange:NULL];
            }
        }
        if (rect.size.height <= 0 &&
            [client respondsToSelector:@selector(attributesForCharacterIndex:lineHeightRectangle:)]) {
            rect = NSZeroRect;
            [client attributesForCharacterIndex:0 lineHeightRectangle:&rect];
        }
    } @catch (NSException *ignored) {
        return NSZeroRect;
    }
    if (rect.size.height <= 0 || (rect.origin.x == 0 && rect.origin.y == 0)) {
        return NSZeroRect;
    }
    // An insertion point has no width, which NSIsEmptyRect would reject.
    rect.size.width = MAX(rect.size.width, 1.0);
    return rect;
}

/// Name of the mode in the language of the interface.
static NSString *vkey_mode_name(BOOL isVi) {
    BOOL uiVi = (vkey_is_ui_vietnamese() != 0);
    if (isVi) {
        return uiVi ? @"Tiếng Việt" : @"Vietnamese";
    }
    return uiVi ? @"Tiếng Anh" : @"English";
}

/// VoiceOver reads this with one voice, which mispronounces a name in another language.
static void vkey_announce_mode(BOOL isVi) {
    NSAccessibilityPostNotificationWithUserInfo(
        NSApp,
        NSAccessibilityAnnouncementRequestedNotification,
        @{
            NSAccessibilityAnnouncementKey: vkey_mode_name(isVi),
            NSAccessibilityPriorityKey: @(NSAccessibilityPriorityHigh),
        }
    );
}

@interface VKeyCaretBadge : NSObject
+ (instancetype)sharedBadge;
- (void)showModeVietnamese:(BOOL)isVi nearClient:(VKeyClient)client;
@end

@implementation VKeyCaretBadge {
    NSPanel *_panel;
    NSTextField *_label;
    NSTimer *_hideTimer;
    /// Counts the badges shown, so that the end of a fade does not hide the next one.
    NSUInteger _shown;
}

+ (instancetype)sharedBadge {
    static VKeyCaretBadge *instance = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        instance = [[VKeyCaretBadge alloc] init];
    });
    return instance;
}

- (instancetype)init {
    self = [super init];
    if (self) {
        NSRect frame = NSMakeRect(0, 0, 28, 24);
        _panel = [[NSPanel alloc] initWithContentRect:frame
                                            styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
                                              backing:NSBackingStoreBuffered
                                                defer:NO];
        _panel.level = NSPopUpMenuWindowLevel;
        _panel.opaque = NO;
        _panel.backgroundColor = [NSColor clearColor];
        _panel.hasShadow = YES;
        _panel.ignoresMouseEvents = YES;
        _panel.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                                    NSWindowCollectionBehaviorFullScreenAuxiliary |
                                    NSWindowCollectionBehaviorTransient;

        NSVisualEffectView *bg = [[NSVisualEffectView alloc] initWithFrame:frame];
        bg.material = NSVisualEffectMaterialHUDWindow;
        bg.state = NSVisualEffectStateActive;
        bg.blendingMode = NSVisualEffectBlendingModeBehindWindow;
        bg.wantsLayer = YES;
        bg.layer.cornerRadius = 7.0;
        bg.layer.masksToBounds = YES;
        bg.layer.borderWidth = 0.5;

        _label = [[NSTextField alloc] initWithFrame:NSMakeRect(0, 3, 28, 18)];
        _label.editable = NO;
        _label.selectable = NO;
        _label.bordered = NO;
        _label.drawsBackground = NO;
        _label.alignment = NSTextAlignmentCenter;
        _label.font = [NSFont systemFontOfSize:12.5 weight:NSFontWeightSemibold];

        [bg addSubview:_label];
        _panel.contentView = bg;
    }
    return self;
}

- (void)showModeVietnamese:(BOOL)isVi nearClient:(VKeyClient)client {
    vkey_announce_mode(isVi); // Whoever cannot see the badge may well have turned it off.
    if (!vkey_should_show_badge()) {
        return;
    }

    NSRect caretRect = vkey_caret_rect(client);
    NSScreen *screen = nil;
    for (NSScreen *candidate in [NSScreen screens]) {
        if (!NSIsEmptyRect(caretRect) && NSPointInRect(caretRect.origin, candidate.frame)) {
            screen = candidate;
            break;
        }
    }

    NSSize size = _panel.frame.size;
    NSPoint origin;
    if (screen != nil) {
        // Just above the caret, or below it when there is no room, never outside the screen.
        NSRect visible = screen.visibleFrame;
        origin = NSMakePoint(caretRect.origin.x + 4.0, NSMaxY(caretRect) + 6.0);
        if (origin.y + size.height > NSMaxY(visible)) {
            origin.y = NSMinY(caretRect) - size.height - 6.0;
        }
        origin.x = MAX(NSMinX(visible), MIN(origin.x, NSMaxX(visible) - size.width));
        origin.y = MAX(NSMinY(visible), origin.y);
    } else {
        // Terminals and some Electron apps do not report a caret. The menu bar icon is the same
        // in both modes, so still show the new mode, near the bottom centre like a system HUD.
        NSRect visible = ([NSScreen mainScreen] ?: [NSScreen screens].firstObject).visibleFrame;
        origin = NSMakePoint(NSMidX(visible) - size.width / 2.0, NSMinY(visible) + 96.0);
    }

    _label.stringValue = isVi ? @"V" : @"E";
    _label.textColor = isVi ? [NSColor controlAccentColor] : [NSColor secondaryLabelColor];

    [_panel setFrameOrigin:origin];
    // A layer keeps the colour of the appearance in which it was set.
    NSView *background = _panel.contentView;
    [background.effectiveAppearance performAsCurrentDrawingAppearance:^{
        background.layer.borderColor = [[NSColor separatorColor] CGColor];
    }];

    [_hideTimer invalidate];
    NSUInteger shown = ++_shown;
    // Going through the animator ends a fade that is still running.
    [NSAnimationContext runAnimationGroup:^(NSAnimationContext *context) {
        context.duration = 0;
        self->_panel.animator.alphaValue = 1.0;
    } completionHandler:nil];
    _panel.alphaValue = 1.0;
    [_panel orderFrontRegardless];

    __weak typeof(self) weakSelf = self;
    _hideTimer = [NSTimer scheduledTimerWithTimeInterval:0.6 repeats:NO block:^(NSTimer * _Nonnull timer) {
        (void)timer;
        __strong typeof(weakSelf) strongSelf = weakSelf;
        if (!strongSelf) return;
        BOOL reduceMotion = [[NSWorkspace sharedWorkspace] accessibilityDisplayShouldReduceMotion];
        if (reduceMotion) {
            [strongSelf->_panel orderOut:nil];
        } else {
            [NSAnimationContext runAnimationGroup:^(NSAnimationContext *context) {
                context.duration = 0.14;
                strongSelf->_panel.animator.alphaValue = 0.0;
            } completionHandler:^{
                if (strongSelf->_shown != shown) return;
                [strongSelf->_panel orderOut:nil];
                strongSelf->_panel.alphaValue = 1.0;
            }];
        }
    }];
}

@end

// ============================================================================
// Client helpers
// ============================================================================

/// Mouse clicks since login. Reading these counters needs no Accessibility or Input Monitoring
/// permission, unlike an event tap or a global event monitor.
static uint32_t vkey_click_count(void) {
    CGEventSourceStateID state = kCGEventSourceStateCombinedSessionState;
    return CGEventSourceCounterForEventType(state, kCGEventLeftMouseDown) +
           CGEventSourceCounterForEventType(state, kCGEventRightMouseDown) +
           CGEventSourceCounterForEventType(state, kCGEventOtherMouseDown);
}

/// Attributes for marked text. A visible underline is thin and grey instead of the black that
/// clients draw by default. To hide it, the colour must be exactly `clearColor`: WebKit draws any
/// other one, however transparent, in black, and without the attribute AppKit draws its own.
/// Chromium takes this very colour as "draw it like the text", which an input method cannot prevent.
static NSDictionary<NSAttributedStringKey, id> *vkey_marked_text_attributes(void) {
    BOOL visible = vkey_should_show_underline() != 0;
    return @{
        NSUnderlineStyleAttributeName: @(NSUnderlineStyleSingle),
        NSUnderlineColorAttributeName: visible ? [NSColor secondaryLabelColor] : [NSColor clearColor],
    };
}

// ============================================================================
// IMKInputController Subclass
// ============================================================================

@interface VKeyInputController : IMKInputController
@end

@implementation VKeyInputController {
    ClientSession *_session;
    NSString *_currentBundleId;
    BOOL _hasMarkedText;
    BOOL _probed;
    /// The word is being finished, and the caret may already be in another field.
    BOOL _finishing;
    uint32_t _clicks;
}

- (instancetype)initWithServer:(IMKServer *)server delegate:(id)delegate client:(id)inputClient {
    self = [super initWithServer:server delegate:delegate client:inputClient];
    if (self) {
        _session = vkey_session_new();
        _hasMarkedText = NO;
    }
    return self;
}

- (void)dealloc {
    if (_session != NULL) {
        vkey_session_free(_session);
        _session = NULL;
    }
}

- (NSUInteger)recognizedEvents:(id)sender {
    return NSEventMaskKeyDown | NSEventMaskFlagsChanged;
}

- (void)activateServer:(id)sender {
    [super activateServer:sender];
    NSString *bid = @"";
    if ([sender respondsToSelector:@selector(bundleIdentifier)]) {
        NSString *b = [sender bundleIdentifier];
        if (b != nil) bid = b;
    }
    _currentBundleId = [bid copy];
    _hasMarkedText = NO;
    _probed = NO;
    _finishing = NO;
    _clicks = vkey_click_count();
    // Single-mode IMK server: internal VI/EN mode switches in-memory with zero TSM/TIS calls.
    vkey_session_activate(_session, [bid UTF8String]);
}

- (void)deactivateServer:(id)sender {
    [self commitComposition:sender];
    vkey_session_deactivate(_session);
    [super deactivateServer:sender];
}

/// Also called by InputMethodKit itself, for example when the focus moves.
- (void)commitComposition:(id)sender {
    VKeyAction action = vkey_session_commit(_session);
    _finishing = YES;
    [self applyAction:action toClient:(sender ?: [self client])];
    _finishing = NO;
}

/// Where the text that the action replaces is in the client's document. Rust decides which range is
/// safe; this only gathers what the client reports. Returns NO if nothing may be changed.
- (BOOL)findRange:(NSRange *)range toReplaceFor:(const VKeyAction *)action inClient:(VKeyClient)client {
    NSRange sel = [self selectionOf:client];
    // A client that stores accents separately needs up to three units for a letter.
    NSString *before = [self textBefore:sel length:action->replace_utf16_len * 3 inClient:client];
    VKeyPlan plan = vkey_plan_replace(
        sel.location != NSNotFound,
        sel.location,
        sel.length,
        [before UTF8String],
        action->expected_old_text,
        _finishing
    );
    switch (plan.kind) {
        case VKeyPlanReplace:
            *range = NSMakeRange(plan.location, plan.length);
            return YES;
        case VKeyPlanUnsupported:
            vkey_session_fallback_hidden_preedit(_session);
            return NO;
        case VKeyPlanGiveUp:
            vkey_session_deactivate(_session);
            return NO;
    }
    return NO;
}

/// Overwrite the end of the current word in the client's document. Returns NO if nothing was changed.
- (BOOL)replaceTextFor:(const VKeyAction *)action with:(NSString *)str inClient:(VKeyClient)client {
    NSRange range;
    if (![self findRange:&range toReplaceFor:action inClient:client]) {
        return NO;
    }
    [client insertText:str replacementRange:range];
    return YES;
}

/// Apply an action and release its strings. A misbehaving client may throw; that must never take
/// the input method, and with it typing in every other app, down.
- (BOOL)applyAction:(VKeyAction)action toClient:(VKeyClient)client {
    BOOL handled = NO;
    @try {
        handled = [self performAction:&action onClient:client];
    } @catch (NSException *exception) {
        NSLog(@"VKey: client %@ raised %@", _currentBundleId, exception.name);
        vkey_session_deactivate(_session);
        _hasMarkedText = NO;
    }
    vkey_action_free(action.text);
    vkey_action_free(action.expected_old_text);
    return handled;
}

- (BOOL)performAction:(const VKeyAction *)actionPtr onClient:(VKeyClient)client {
    VKeyAction action = *actionPtr;
    BOOL handled = NO;

    switch (action.kind) {
        case VKeyActionPassThrough:
            handled = (action.pass_key == 0);
            break;

        case VKeyActionSetMarkedText: {
            NSString *str = action.text ? [NSString stringWithUTF8String:action.text] : @"";
            NSRange replaced = NSMakeRange(NSNotFound, 0);
            if (action.replace_utf16_len > 0 &&
                ![self findRange:&replaced toReplaceFor:&action inClient:client]) {
                // When nothing could be replaced, the key itself still has to reach the app.
                break;
            }
            NSAttributedString *marked =
                [[NSAttributedString alloc] initWithString:str attributes:vkey_marked_text_attributes()];
            [client setMarkedText:marked
                   selectionRange:NSMakeRange(str.length, 0)
                 replacementRange:replaced];
            _hasMarkedText = (str.length > 0);
            handled = YES;
            break;
        }

        case VKeyActionCommitText: {
            NSString *str = action.text ? [NSString stringWithUTF8String:action.text] : @"";
            if (_hasMarkedText || str.length > 0) {
                [client insertText:str replacementRange:NSMakeRange(NSNotFound, 0)];
            }
            _hasMarkedText = NO;
            handled = (action.pass_key == 0);
            break;
        }

        case VKeyActionDirectReplace: {
            NSString *str = action.text ? [NSString stringWithUTF8String:action.text] : @"";
            if (action.replace_utf16_len == 0 && str.length == 0) {
                handled = (action.pass_key == 0);
                break;
            }
            if (action.replace_utf16_len == 0) {
                // Pure insertion: skip synchronous `selectedRange` XPC round-trip.
                [client insertText:str replacementRange:NSMakeRange(NSNotFound, 0)];
                handled = (action.pass_key == 0);
                break;
            }

            // When nothing could be replaced, the key itself still has to reach the app.
            handled = [self replaceTextFor:&action with:str inClient:client] && action.pass_key == 0;
            break;
        }

        case VKeyActionToggledMode: {
            if (action.replace_utf16_len > 0) {
                NSString *str = action.text ? [NSString stringWithUTF8String:action.text] : @"";
                [self replaceTextFor:&action with:str inClient:client];
            } else if (action.text != NULL) {
                NSString *str = [NSString stringWithUTF8String:action.text];
                if (str.length > 0 || _hasMarkedText) {
                    [client insertText:str replacementRange:NSMakeRange(NSNotFound, 0)];
                }
                _hasMarkedText = NO;
            } else if (_hasMarkedText) {
                [self commitComposition:client];
            }
            BOOL isVi = (action.is_vietnamese != 0);
            [[VKeyCaretBadge sharedBadge] showModeVietnamese:isVi nearClient:client];
            handled = (action.pass_key == 0);
            break;
        }
    }
    return handled;
}

/// The client's selection, or `NSNotFound` if it does not answer.
- (NSRange)selectionOf:(VKeyClient)client {
    @try {
        if ([client respondsToSelector:@selector(selectedRange)]) {
            return [client selectedRange];
        }
    } @catch (NSException *ignored) {
    }
    return NSMakeRange(NSNotFound, 0);
}

/// The client's marked text, or `NSNotFound` if it does not answer.
- (NSRange)markedRangeOf:(VKeyClient)client {
    @try {
        if ([client respondsToSelector:@selector(markedRange)]) {
            return [client markedRange];
        }
    } @catch (NSException *ignored) {
    }
    return NSMakeRange(NSNotFound, 0);
}

/// The client's text in `range`, or nil if it does not answer.
- (NSString *)textIn:(NSRange)range ofClient:(VKeyClient)client {
    @try {
        if ([client respondsToSelector:@selector(attributedSubstringFromRange:)]) {
            NSString *text = [client attributedSubstringFromRange:range].string;
            // A range that starts inside an emoji can give the whole emoji: one unit more, or many
            // for a flag or a family. Anything else that is longer is other text.
            if (text.length > 0 &&
                (text.length <= range.length + 1 ||
                 NSMaxRange([text rangeOfComposedCharacterSequenceAtIndex:0]) >
                     text.length - range.length)) {
                return text;
            }
        }
    } @catch (NSException *ignored) {
    }
    @try {
        if ([client respondsToSelector:@selector(stringFromRange:actualRange:)]) {
            NSRange actual = range;
            NSString *text = [client stringFromRange:range actualRange:&actual];
            // Text from somewhere else is not the text before the caret.
            if (text.length > 0 && NSMaxRange(actual) == NSMaxRange(range)) {
                return text;
            }
        }
    } @catch (NSException *ignored) {
    }
    return nil;
}

/// Up to `length` UTF-16 units of the client's text just before `sel`, or nil if it does not answer.
- (NSString *)textBefore:(NSRange)sel length:(NSUInteger)length inClient:(VKeyClient)client {
    if (sel.location == NSNotFound || sel.location == 0) {
        return nil;
    }
    NSUInteger len = MIN(length, sel.location);
    NSString *text = [self textIn:NSMakeRange(sel.location - len, len) ofClient:client];
    // The range can start inside an emoji. Half of one cannot be converted to UTF-8.
    if (text.length > 0 && CFStringIsSurrogateLowCharacter([text characterAtIndex:0])) {
        text = [text substringFromIndex:1];
    }
    return text;
}

/// Before a word starts, check that the client reports its caret and text at all. Finding out while
/// editing the word would lose its diacritics. Until the client has done so, ask again within the
/// word, so that it is composed no longer than necessary.
- (void)probeClientIfNeeded:(VKeyClient)client forKey:(NSEvent *)event {
    size_t length =
        vkey_session_probe_length(_session, _probed, event.keyCode, [event.characters UTF8String]);
    if (length == 0) {
        return;
    }
    _probed = YES;
    NSRange sel = [self selectionOf:client];
    if (_hasMarkedText && sel.length == 0) {
        // Qt reports the caret before the marked text instead of behind it.
        NSRange marked = [self markedRangeOf:client];
        if (marked.location != NSNotFound && marked.location == sel.location) {
            sel.location = NSMaxRange(marked);
        }
    }
    NSString *before = [self textBefore:sel length:length inClient:client];
    vkey_session_probed(
        _session,
        sel.location != NSNotFound,
        sel.location,
        sel.length,
        [before UTF8String]
    );
}

/// A click may have moved the caret, also into another field, and makes Control and Shift part of
/// a chord.
- (void)noteClicks {
    uint32_t clicks = vkey_click_count();
    if (clicks != _clicks) {
        _clicks = clicks;
        _probed = NO;
        vkey_session_pointer_moved(_session);
    }
}

- (BOOL)handleEvent:(NSEvent *)event client:(id)sender {
    [self noteClicks];
    if (event.type == NSEventTypeFlagsChanged) {
        VKeyAction action = vkey_session_handle_flags(_session, (uint64_t)event.modifierFlags);
        [self applyAction:action toClient:sender];
        // Never swallow modifier changes: the app would think Control or Shift is still held.
        return NO;
    }

    if (event.type == NSEventTypeKeyDown) {
        const NSEventModifierFlags shortcut =
            NSEventModifierFlagCommand | NSEventModifierFlagControl | NSEventModifierFlagOption;
        if ((event.modifierFlags & shortcut) == 0) {
            [self probeClientIfNeeded:sender forKey:event];
            if (vkey_session_needs_selection(_session, event.keyCode)) {
                NSRange sel = [self selectionOf:sender];
                vkey_session_set_has_selection(_session, sel.location != NSNotFound && sel.length > 0);
            }
        }
        NSString *chars = event.characters ?: @"";
        VKeyAction action = vkey_session_handle_key(
            _session,
            event.keyCode,
            (uint64_t)event.modifierFlags,
            [chars UTF8String],
            [event.charactersIgnoringModifiers UTF8String],
            event.isARepeat
        );
        return [self applyAction:action toClient:sender];
    }

    return NO;
}

// ============================================================================
// Native Input Menu
// ============================================================================

- (NSMenu *)menu {
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@"VKey"];
    BOOL isVi = (vkey_session_is_vi(_session) != 0);
    BOOL uiVi = (vkey_is_ui_vietnamese() != 0);

    // The menu bar icon does not change with the mode, so the menu states it explicitly.
    NSMenuItem *viItem = [[NSMenuItem alloc]
        initWithTitle:vkey_mode_name(YES)
               action:(isVi ? @selector(vkeyNoAction:) : @selector(vkeyToggleModeAction:))
        keyEquivalent:@""];
    viItem.target = self;
    viItem.state = isVi ? NSControlStateValueOn : NSControlStateValueOff;
    [menu addItem:viItem];

    NSMenuItem *enItem = [[NSMenuItem alloc]
        initWithTitle:vkey_mode_name(NO)
               action:(isVi ? @selector(vkeyToggleModeAction:) : @selector(vkeyNoAction:))
        keyEquivalent:@""];
    enItem.target = self;
    enItem.state = isVi ? NSControlStateValueOff : NSControlStateValueOn;
    [menu addItem:enItem];

    const char *symbols = vkey_toggle_hotkey_symbols();
    if (symbols != NULL) {
        NSString *format = uiVi ? @"Phím chuyển nhanh: %@" : @"Quick switch: %@";
        NSMenuItem *hint = [[NSMenuItem alloc]
            initWithTitle:[NSString stringWithFormat:format, [NSString stringWithUTF8String:symbols]]
                   action:nil
            keyEquivalent:@""];
        hint.enabled = NO;
        [menu addItem:hint];
    }

    [menu addItem:[NSMenuItem separatorItem]];

    // Without an action, macOS shows an item as disabled.
    BOOL locked = (vkey_is_method_locked() != 0);
    [self addMethod:"telex" title:@"Telex" action:(locked ? NULL : @selector(vkeyUseTelexAction:)) toMenu:menu];
    [self addMethod:"simple_telex"
              title:@"Simple Telex"
             action:(locked ? NULL : @selector(vkeyUseSimpleTelexAction:))
             toMenu:menu];
    [self addMethod:"vni" title:@"VNI" action:(locked ? NULL : @selector(vkeyUseVniAction:)) toMenu:menu];
    char *customName = vkey_custom_method_name();
    if (customName != NULL) {
        NSMenuItem *customItem =
            [[NSMenuItem alloc] initWithTitle:([NSString stringWithUTF8String:customName] ?: @"?")
                                       action:(locked ? NULL : @selector(vkeyNoAction:))
                                keyEquivalent:@""];
        vkey_action_free(customName);
        customItem.target = self;
        customItem.state = NSControlStateValueOn;
        [menu addItem:customItem];
    }

    [menu addItem:[NSMenuItem separatorItem]];

    NSMenuItem *settingsItem = [[NSMenuItem alloc]
        initWithTitle:(uiVi ? @"Cài đặt VKey…" : @"VKey Settings…")
               action:@selector(vkeyOpenSettingsAction:)
        keyEquivalent:@""];
    settingsItem.target = self;
    [menu addItem:settingsItem];

    NSMenuItem *reportItem = [[NSMenuItem alloc]
        initWithTitle:(uiVi ? @"Báo lỗi gõ phím…" : @"Report a Typing Problem…")
               action:@selector(vkeyReportIssueAction:)
        keyEquivalent:@""];
    reportItem.target = self;
    [menu addItem:reportItem];

    return menu;
}

- (void)addMethod:(const char *)methodId title:(NSString *)title action:(SEL)action toMenu:(NSMenu *)menu {
    NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:title action:action keyEquivalent:@""];
    item.target = self;
    item.state = vkey_is_method(methodId) ? NSControlStateValueOn : NSControlStateValueOff;
    [menu addItem:item];
}

- (void)vkeyNoAction:(id)sender {
}

// One action per method: InputMethodKit does not promise to pass on data attached to a menu item.
- (void)vkeyUseTelexAction:(id)sender {
    [self useMethod:"telex"];
}

- (void)vkeyUseSimpleTelexAction:(id)sender {
    [self useMethod:"simple_telex"];
}

- (void)vkeyUseVniAction:(id)sender {
    [self useMethod:"vni"];
}

- (void)useMethod:(const char *)methodId {
    [self commitComposition:[self client]];
    if (vkey_choose_method(methodId) == 0) {
        NSBeep();
    }
}

- (void)vkeyToggleModeAction:(id)sender {
    id client = [self client];
    [self commitComposition:client];
    int isVi = vkey_session_toggle_mode(_session);
    [[VKeyCaretBadge sharedBadge] showModeVietnamese:(isVi != 0) nearClient:client];
}

- (void)vkeyOpenSettingsAction:(id)sender {
    NSWorkspace *ws = [NSWorkspace sharedWorkspace];
    NSURL *appURL = [ws URLForApplicationWithBundleIdentifier:kVKeySettingsBundleId];
    if (appURL != nil) {
        NSWorkspaceOpenConfiguration *cfg = [NSWorkspaceOpenConfiguration configuration];
        [ws openApplicationAtURL:appURL configuration:cfg completionHandler:nil];
        return;
    }
    NSArray<NSString *> *candidates = @[
        @"/Applications/VKey.app",
        [NSHomeDirectory() stringByAppendingPathComponent:@"Applications/VKey.app"],
    ];
    for (NSString *path in candidates) {
        if ([[NSFileManager defaultManager] fileExistsAtPath:path]) {
            [ws openApplicationAtURL:[NSURL fileURLWithPath:path]
                       configuration:[NSWorkspaceOpenConfiguration configuration]
                   completionHandler:nil];
            return;
        }
    }
}

- (void)vkeyReportIssueAction:(id)sender {
    const char *bid = _currentBundleId ? [_currentBundleId UTF8String] : "unknown";
    char *urlC = vkey_build_issue_url(bid);
    if (urlC != NULL) {
        NSString *urlStr = [NSString stringWithUTF8String:urlC];
        vkey_action_free(urlC);
        NSURL *url = [NSURL URLWithString:urlStr];
        if (url != nil) {
            [[NSWorkspace sharedWorkspace] openURL:url];
        }
    }
}

@end

// ============================================================================
// Application Delegate & Entrypoint
// ============================================================================

@interface VKeyAppDelegate : NSObject <NSApplicationDelegate>
@property (nonatomic, strong) NSTimer *memoryTimer;
@end

@implementation VKeyAppDelegate

- (void)applicationDidFinishLaunching:(NSNotification *)notification {
    NSString *bundleId = [[NSBundle mainBundle] bundleIdentifier] ?: @"dev.vkey.inputmethod.vkey";

    // Periodic memory hygiene check: only self-exit if VKey is NOT the currently selected input
    // source (terminating the active IMK server makes macOS fall back to ABC) and private dirty
    // `phys_footprint` exceeds the leak ceiling after extended idle.
    self.memoryTimer = [NSTimer scheduledTimerWithTimeInterval:60.0 repeats:YES block:^(NSTimer * _Nonnull timer) {
        (void)timer;
        TISInputSourceRef current = TISCopyCurrentKeyboardInputSource();
        if (current == NULL) {
            return; // VKey may be the one selected.
        }
        CFStringRef curBid = (CFStringRef)TISGetInputSourceProperty(current, kTISPropertyBundleID);
        BOOL vkeyActive = (curBid != NULL && [(__bridge NSString *)curBid isEqualToString:bundleId]);
        CFRelease(current);
        if (vkeyActive) {
            return;
        }
        task_vm_info_data_t vmInfo;
        mach_msg_type_number_t count = TASK_VM_INFO_COUNT;
        if (task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&vmInfo, &count) == KERN_SUCCESS) {
            if (vkey_should_idle_exit((uint64_t)vmInfo.phys_footprint)) {
                [NSApp terminate:nil];
            }
        }
    }];
    self.memoryTimer.tolerance = 15.0;
}

@end

static IMKServer *gVKeyIMKServer = nil;
static VKeyAppDelegate *gVKeyAppDelegate = nil;

/// `vkey-ime --register-input-source`: make this bundle known to macOS, then exit.
int vkey_imk_register_input_source(void) {
    @autoreleasepool {
        alarm(15); // The installer waits for this process, so it must not hang.
        NSURL *url = [[NSBundle mainBundle] bundleURL];
        return TISRegisterInputSource((__bridge CFURLRef)url) == noErr ? 0 : 1;
    }
}

int vkey_imk_run_main(void) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        gVKeyAppDelegate = [[VKeyAppDelegate alloc] init];
        app.delegate = gVKeyAppDelegate;

        // Initialize IMKServer before `[app run]` (standard InputMethodKit lifecycle) using the
        // `<bundleId>_Connection` name while omitting `InputMethodConnectionName` from Info.plist.
        NSBundle *bundle = [NSBundle mainBundle];
        NSString *bundleId = [bundle bundleIdentifier] ?: @"dev.vkey.inputmethod.vkey";
        NSString *connName = [NSString stringWithFormat:@"%@_Connection", bundleId];
        gVKeyIMKServer = [[IMKServer alloc] initWithName:connName bundleIdentifier:bundleId];
        if (gVKeyIMKServer == nil) {
            // Another copy still owns the connection. Exit so macOS can launch a fresh one,
            // rather than idling as a process that never receives a key.
            NSLog(@"VKey: could not open IMK connection %@", connName);
            return 1;
        }

        [app run];
    }
    return 0;
}

// The functions below are called from Rust. An exception must not pass through its frames.

char *vkey_read_clipboard(void) {
    @autoreleasepool { @try {
        NSString *str = [[NSPasteboard generalPasteboard] stringForType:NSPasteboardTypeString];
        if (str == nil) {
            return NULL;
        }
        // Cap pasteboard read at 32,768 UTF-16 code units before UTF-8 conversion
        // so large clipboard payloads never stall the IME event loop.
        if (str.length > 32768) {
            NSRange safeRange = [str rangeOfComposedCharacterSequencesForRange:NSMakeRange(0, 32768)];
            str = [str substringWithRange:safeRange];
        }
        const char *utf8 = [str UTF8String];
        if (utf8 == NULL) {
            return NULL;
        }
        return strdup(utf8);
    } @catch (NSException *ignored) {
        return NULL;
    } }
}

void vkey_free_c_string(char *ptr) {
    if (ptr != NULL) {
        free(ptr);
    }
}

static NSString *const kVKeyCaretAppsKey = @"AppsReportingCaret";

/// The bundle IDs saved by `vkey_save_caret_apps`, one per line, to be freed with
/// `vkey_free_c_string`, or null.
char *vkey_load_caret_apps(void) {
    @autoreleasepool { @try {
        NSArray<NSString *> *apps =
            [[NSUserDefaults standardUserDefaults] stringArrayForKey:kVKeyCaretAppsKey];
        const char *utf8 = [apps componentsJoinedByString:@"\n"].UTF8String;
        return utf8 != NULL ? strdup(utf8) : NULL;
    } @catch (NSException *ignored) {
        return NULL;
    } }
}

void vkey_save_caret_apps(const char *lines) {
    @autoreleasepool { @try {
        NSString *joined = lines != NULL ? [NSString stringWithUTF8String:lines] : nil;
        NSArray<NSString *> *apps =
            joined.length > 0 ? [joined componentsSeparatedByString:@"\n"] : @[];
        [[NSUserDefaults standardUserDefaults] setObject:apps forKey:kVKeyCaretAppsKey];
    } @catch (NSException *ignored) {
    } }
}

int vkey_imk_system_language_is_vi(void) {
    @autoreleasepool { @try {
        NSString *preferred = [[NSLocale preferredLanguages] firstObject] ?: @"en";
        return [preferred hasPrefix:@"vi"] ? 1 : 0;
    } @catch (NSException *ignored) {
        return 0;
    } }
}
