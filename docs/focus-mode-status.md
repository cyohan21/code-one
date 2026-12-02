# Focus mode readiness

Task lists are separate from Automations and can be used independently. Focus activation remains disabled until all approved enforcement paths are implemented and verified:

1. Website restrictions inside a Code: One browser surface.
2. Website restrictions in supported external browsers through browser extensions.
3. Application restrictions on macOS.

The current macOS app has no embedded browsing surface, so path 1 needs a deliberate product surface before it can be enforced. Browser extensions can block matching requests with declarative rules, but each supported browser still needs a built, installed, and tested extension.

The obvious native app-shield path is not available to this desktop target: Apple documents Family Controls and Managed Settings as iOS and visionOS capabilities, not macOS. Apple also requires the Family Controls entitlement for those platforms and additional entitlement approval for distribution. Do not substitute a best-effort process killer or a hosts-file edit and label it equivalent enforcement. Revisit the macOS path only if a supported API or an explicitly approved, user-installed helper can provide reliable, reversible restrictions.

Until all three paths are verified together, the Tasks page may store task lists and restriction preferences, but it must report Focus as unavailable, must not claim anything is blocked, and must not offer Unlock focus or automatic task-completion behavior.

References: [Apple Family Controls configuration](https://developer.apple.com/documentation/xcode/configuring-family-controls), [requesting the Family Controls entitlement](https://developer.apple.com/documentation/FamilyControls/requesting-the-family-controls-entitlement), and [Safari declarative content blocking](https://developer.apple.com/documentation/safariservices/blocking-content-with-your-safari-web-extension).
