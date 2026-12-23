use leptos::prelude::*;

#[component]
pub fn IconKeyboard() -> impl IntoView {
    view! {
        <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <rect x="2" y="4.5" width="16" height="11" rx="2.2" />
            <path d="M5.5 8.2h.01M8.5 8.2h.01M11.5 8.2h.01M14.5 8.2h.01M6.5 11.8h7" />
        </svg>
    }
}

#[component]
pub fn IconSpark() -> impl IntoView {
    view! {
        <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M10 2.5l1.9 4.7 4.6 1.8-4.6 1.8L10 15.5l-1.9-4.7-4.6-1.8 4.6-1.8L10 2.5z" />
        </svg>
    }
}

#[component]
pub fn IconApps() -> impl IntoView {
    view! {
        <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <rect x="3" y="3" width="6" height="6" rx="1.4" />
            <rect x="11" y="3" width="6" height="6" rx="1.4" />
            <rect x="3" y="11" width="6" height="6" rx="1.4" />
            <rect x="11" y="11" width="6" height="6" rx="1.4" />
        </svg>
    }
}

#[component]
pub fn IconMacros() -> impl IntoView {
    view! {
        <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M4 6h5M4 10h3M4 14h5M12 6l4 4-4 4" />
        </svg>
    }
}

#[component]
pub fn IconTools() -> impl IntoView {
    view! {
        <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M4 7h12M13 4l3 3-3 3M16 13H4M7 10l-3 3 3 3" />
        </svg>
    }
}

#[component]
pub fn IconInfo() -> impl IntoView {
    view! {
        <svg viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <circle cx="10" cy="10" r="7.5" />
            <path d="M10 9v4.5M10 6.5h.01" />
        </svg>
    }
}
