#include "vkey_fcitx5.h"

#include <fcitx-utils/capabilityflags.h>
#include <fcitx-utils/key.h>
#include <fcitx-utils/misc.h>
#include <fcitx-utils/textformatflags.h>
#include <fcitx/action.h>
#include <fcitx/addonfactory.h>
#include <fcitx/addonmanager.h>
#include <fcitx/inputcontext.h>
#include <fcitx/inputcontextmanager.h>
#include <fcitx/inputcontextproperty.h>
#include <fcitx/inputmethodengine.h>
#include <fcitx/inputpanel.h>
#include <fcitx/instance.h>
#include <fcitx/statusarea.h>
#include <fcitx/surroundingtext.h>
#include <fcitx/text.h>
#include <fcitx/userinterfacemanager.h>

#ifdef VKEY_HAS_CLIPBOARD_ADDON
#include <clipboard_public.h>
#endif

#include <memory>
#include <string>

namespace {

class VKeyState final : public fcitx::InputContextProperty {
public:
    VKeyState() : session_(vkey_fcitx_session_new()) {}
    ~VKeyState() override { vkey_fcitx_session_free(session_); }

    FcitxSession *session() const { return session_; }

private:
    FcitxSession *session_;
};

class VKeyEngine final : public fcitx::InputMethodEngineV2 {
public:
    explicit VKeyEngine(fcitx::Instance *instance)
        : instance_(instance),
          factory_([](fcitx::InputContext &) { return new VKeyState(); }) {
        instance_->inputContextManager().registerProperty("vkeyState", &factory_);

        modeAction_ = std::make_unique<fcitx::SimpleAction>();
        modeAction_->setIcon("vkey");
        modeAction_->setShortText("V");
        modeAction_->setLongText("VKey — Vietnamese");
        modeAction_->connect<fcitx::SimpleAction::Activated>(
            [this](fcitx::InputContext *ic) {
                auto *session = ic->propertyFor(&factory_)->session();
                syncSurrounding(ic, session);
                auto action = vkey_fcitx_toggle_mode(session);
                applyAction(ic, action);
            });
        instance_->userInterfaceManager().registerAction("vkey-mode", modeAction_.get());

        // VKey's settings live in its own app, which the package installs with the addon.
        settingsAction_ = std::make_unique<fcitx::SimpleAction>();
        settingsAction_->setShortText("VKey Settings");
        settingsAction_->connect<fcitx::SimpleAction::Activated>(
            [](fcitx::InputContext *) { fcitx::startProcess({"vkey-settings"}); });
        instance_->userInterfaceManager().registerAction("vkey-settings", settingsAction_.get());
    }

    void activate(const fcitx::InputMethodEntry &, fcitx::InputContextEvent &event) override {
        auto *ic = event.inputContext();
        auto *state = ic->propertyFor(&factory_);
        const std::string prog = ic->program();
        const int isVi = vkey_fcitx_activate(state->session(), prog.c_str());
        ic->statusArea().addAction(fcitx::StatusGroup::InputMethod, modeAction_.get());
        ic->statusArea().addAction(fcitx::StatusGroup::InputMethod, settingsAction_.get());
        updateModeAction(ic, isVi != 0);
    }

    void deactivate(const fcitx::InputMethodEntry &entry,
                    fcitx::InputContextEvent &event) override {
        auto *ic = event.inputContext();
        // On focus loss Fcitx or the client commits the visible preedit; committing here as well
        // would duplicate the word. Switching to another input method leaves it to us, and so does a
        // client that commits by itself but was never shown the word.
        const auto caps = ic->capabilityFlags();
        const bool clientLacksWord = caps.test(fcitx::CapabilityFlag::ClientUnfocusCommit) &&
                                     !caps.test(fcitx::CapabilityFlag::Preedit);
        if (event.type() == fcitx::EventType::InputContextSwitchInputMethod || clientLacksWord) {
            auto *session = ic->propertyFor(&factory_)->session();
            syncSurrounding(ic, session);
            auto action = vkey_fcitx_finish(session);
            applyAction(ic, action);
        }
        reset(entry, event);
        ic->statusArea().removeAction(modeAction_.get());
        ic->statusArea().removeAction(settingsAction_.get());
    }

    void reset(const fcitx::InputMethodEntry &, fcitx::InputContextEvent &event) override {
        auto *ic = event.inputContext();
        auto *state = ic->propertyFor(&factory_);
        vkey_fcitx_reset(state->session());
        clearPreedit(ic);
    }

    void keyEvent(const fcitx::InputMethodEntry &, fcitx::KeyEvent &event) override {
        auto *ic = event.inputContext();
        auto *state = ic->propertyFor(&factory_);

        // Fcitx5 can be set up to send password fields to input methods.
        if (ic->capabilityFlags().test(fcitx::CapabilityFlag::Password)) {
            return;
        }

        const auto rawKey = event.rawKey();
        const uint32_t keysym = static_cast<uint32_t>(rawKey.sym());
        const uint32_t mods = static_cast<uint32_t>(rawKey.states());
        const int isRelease = event.isRelease() ? 1 : 0;

        // Releasing a modifier can switch the mode, which finishes the word.
        if (!event.isRelease() || rawKey.isModifier()) {
            syncSurrounding(ic, state->session());
        }

        ClipboardRequest clipboard{this, ic, {}};
        auto action = vkey_fcitx_process_key(state->session(), keysym, mods, isRelease,
                                             &VKeyEngine::readClipboard, &clipboard);
        const bool consume = (action.pass_key == 0);
        applyAction(ic, action);
        if (consume) {
            event.filterAndAccept();
        }
    }

    std::string subMode(const fcitx::InputMethodEntry &, fcitx::InputContext &ic) override {
        auto *state = ic.propertyFor(&factory_);
        return vkey_fcitx_is_vi(state->session()) ? "Vietnamese" : "English";
    }

    std::string subModeLabelImpl(const fcitx::InputMethodEntry &,
                                 fcitx::InputContext &ic) override {
        auto *state = ic.propertyFor(&factory_);
        return vkey_fcitx_is_vi(state->session()) ? "V" : "E";
    }

private:
#ifdef VKEY_HAS_CLIPBOARD_ADDON
    FCITX_ADDON_DEPENDENCY_LOADER(clipboard, instance_->addonManager());
#endif

    struct ClipboardRequest {
        VKeyEngine *engine;
        fcitx::InputContext *ic;
        std::string text;
    };

    /// Fcitx5 already knows the clipboard. Without its addon, the Rust side runs a program instead.
    static const char *readClipboard(void *context) {
        auto *request = static_cast<ClipboardRequest *>(context);
#ifdef VKEY_HAS_CLIPBOARD_ADDON
        try {
            if (auto *addon = request->engine->clipboard()) {
                request->text = addon->call<fcitx::IClipboard::clipboard>(request->ic);
            }
        } catch (...) {
            request->text.clear();
        }
#endif
        return request->text.empty() ? nullptr : request->text.c_str();
    }

    void syncSurrounding(fcitx::InputContext *ic, FcitxSession *session) {
        if (!vkey_fcitx_wants_surrounding(session)) {
            return;
        }
        const auto &around = ic->surroundingText();
        const bool known = ic->capabilityFlags().test(fcitx::CapabilityFlag::SurroundingText) &&
                           around.isValid();
        vkey_fcitx_set_surrounding(session, known ? around.text().c_str() : nullptr,
                                   around.cursor(), around.anchor());
    }

    void showPreedit(fcitx::InputContext *ic, const fcitx::Text &preedit) {
        auto &panel = ic->inputPanel();
        // Set even if the client cannot show it: Fcitx commits it when the focus leaves.
        panel.setClientPreedit(preedit);
        ic->updatePreedit();
        const bool inPanel = !ic->capabilityFlags().test(fcitx::CapabilityFlag::Preedit);
        if (inPanel || !panel.preedit().empty()) {
            panel.setPreedit(inPanel ? preedit : fcitx::Text());
            ic->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
        }
    }

    void clearPreedit(fcitx::InputContext *ic) { showPreedit(ic, fcitx::Text()); }

    void updateModeAction(fcitx::InputContext *ic, bool isVi) {
        modeAction_->setShortText(isVi ? "V" : "E");
        modeAction_->setLongText(isVi ? "VKey — Vietnamese" : "VKey — English");
        modeAction_->update(ic);
        ic->updateUserInterface(fcitx::UserInterfaceComponent::StatusArea);
    }

    void applyAction(fcitx::InputContext *ic, VKeyFcitxAction &action) {
        switch (action.kind) {
        case VKEY_FCITX_PASS_THROUGH:
            break;
        case VKEY_FCITX_UPDATE_PREEDIT: {
            fcitx::Text preedit;
            if (action.text != nullptr && action.text[0] != '\0') {
                const auto flags = action.show_underline != 0
                                       ? fcitx::TextFormatFlag::Underline
                                       : fcitx::TextFormatFlag::NoFlag;
                preedit.append(action.text, flags);
                preedit.setCursor(static_cast<int>(preedit.textLength()));
            }
            showPreedit(ic, preedit);
            break;
        }
        case VKEY_FCITX_COMMIT_TEXT:
            clearPreedit(ic);
            if (action.text != nullptr && action.text[0] != '\0') {
                ic->commitString(action.text);
            }
            break;
        case VKEY_FCITX_DIRECT_REPLACE:
            if (action.delete_surrounding_chars > 0) {
                ic->deleteSurroundingText(-static_cast<int>(action.delete_surrounding_chars),
                                          action.delete_surrounding_chars);
            }
            if (action.text != nullptr && action.text[0] != '\0') {
                ic->commitString(action.text);
            }
            break;
        case VKEY_FCITX_TOGGLED_MODE:
            clearPreedit(ic);
            if (action.delete_surrounding_chars > 0) {
                ic->deleteSurroundingText(-static_cast<int>(action.delete_surrounding_chars),
                                          action.delete_surrounding_chars);
            }
            if (action.text != nullptr && action.text[0] != '\0') {
                ic->commitString(action.text);
            }
            updateModeAction(ic, action.is_vietnamese != 0);
            break;
        }
        vkey_fcitx_free_str(action.text);
        action.text = nullptr;
    }

    fcitx::Instance *instance_;
    fcitx::FactoryFor<VKeyState> factory_;
    std::unique_ptr<fcitx::SimpleAction> modeAction_;
    std::unique_ptr<fcitx::SimpleAction> settingsAction_;
};

class VKeyAddonFactory final : public fcitx::AddonFactory {
public:
    fcitx::AddonInstance *create(fcitx::AddonManager *manager) override {
        return new VKeyEngine(manager->instance());
    }
};

} // namespace

FCITX_ADDON_FACTORY(VKeyAddonFactory)
