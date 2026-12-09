"use client";

import { STORAGE_KEYS, writeStoredPreference } from "@/lib/browser-storage";

import { useTranslation, useLanguageStore } from "@/lib/i18n";

import { useCallback, type MouseEvent } from "react";
import { useRouter } from "next/navigation";
import Link from "next/link";
import {
  Mail,
  Settings,
  Moon,
  Sun,
  Keyboard,
  LogOut,
  Users,
  Mails,
  Volleyball,
  CircleHelp,
  ShieldCheck,
} from "lucide-react";
import { Tooltip } from "radix-ui";
import { apiPost } from "@/lib/api";
import { brand } from "@/lib/brand";
import { runThemeSpreadTransition } from "@/lib/motion/theme-spread";
import { cn } from "@/lib/utils";
import { useUiStore } from "@/stores/useUiStore";
import { useAuthStore } from "@/stores/useAuthStore";
import { useAccountUnreadCounts } from "@/hooks/useAccountUnreadCounts";
import { useUpdateDisplayPreferences } from "@/hooks/useDisplayPreferences";
import { ConnectionStatus } from "@/components/shared/ConnectionStatus";
import { useProviderAdminAccess } from "@/integrations/useProviderAdminAccess";
import { useWsStatus } from "@/lib/ws-context";
import { AccountSwitcher } from "@/components/accounts/AccountSwitcher";

type NavButtonClickEvent = MouseEvent<Element>;

function NavButton({
  icon,
  label,
  badge,
  active,
  disabled,
  onClick,
}: {
  icon: React.ReactNode;
  label: string;
  badge?: string;
  active?: boolean;
  disabled?: boolean;
  onClick?: (event: NavButtonClickEvent) => void;
}) {
  const { t } = useTranslation();
  const tooltipLabel = disabled ? t("{label} (coming soon)", { label }) : label;

  return (
    <Tooltip.Root>
      <Tooltip.Trigger asChild>
        <button
          type="button"
          disabled={disabled}
          onClick={onClick}
          aria-label={tooltipLabel}
          aria-current={active ? "page" : undefined}
          className={cn(
            "relative flex size-10 items-center justify-center rounded-lg transition-colors",
            disabled
              ? "cursor-default text-sidebar-foreground/30"
              : "text-sidebar-foreground/70 hover:bg-sidebar-foreground/10 hover:text-sidebar-foreground",
            active && "bg-sidebar-accent text-sidebar-foreground",
          )}
        >
          {icon}
          {badge && (
            <span
              aria-hidden="true"
              className="pointer-events-none absolute -right-0.5 -top-0.5 flex size-5 items-center justify-center rounded-full bg-primary text-[10px] font-semibold leading-none text-primary-foreground ring-2 ring-sidebar tabular-nums"
            >
              {badge}
            </span>
          )}
        </button>
      </Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Content
          side="right"
          sideOffset={8}
          className="rounded-md bg-popover px-2.5 py-1.5 text-xs font-medium text-popover-foreground shadow-md border border-border animate-in fade-in-0 zoom-in-95"
        >
          {tooltipLabel}
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}

function useResolvedTheme() {
  const theme = useUiStore((s) => s.theme);
  if (theme === "system") {
    if (typeof window === "undefined") return "light";
    return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  }
  return theme;
}

const THEME_STORAGE_KEY = STORAGE_KEYS.theme;

export function NavRail() {
  const { t, language } = useTranslation();
  const setLanguage = useLanguageStore((state) => state.setLanguage);
  const { status: wsStatus, failCount: wsFailCount } = useWsStatus();
  const router = useRouter();
  const canManageUsers = useProviderAdminAccess();
  const viewMode = useUiStore((s) => s.viewMode);
  const setViewMode = useUiStore((s) => s.setViewMode);
  const setActiveFolder = useUiStore((s) => s.setActiveFolder);
  const clearSearch = useUiStore((s) => s.clearSearch);
  const setTheme = useUiStore((s) => s.setTheme);
  const effectiveAnimationMode = useUiStore((s) => s.effectiveAnimationMode);
  const updatePrefs = useUpdateDisplayPreferences();
  const resolvedTheme = useResolvedTheme();
  const accounts = useAuthStore((s) => s.accounts);
  const unreadCounts = useAccountUnreadCounts();
  const accountCounts = accounts.map((account) => unreadCounts[account.id]);
  const totalUnreadCount = accountCounts.reduce(
    (total, unread) => total + (unread?.isError ? 0 : unread?.count ?? 0),
    0,
  );
  const hasUnknownCounts = accountCounts.some((unread) => unread?.count == null || unread.isError);
  const unreadBadge = totalUnreadCount > 0
    ? totalUnreadCount > 99 ? "99+" : `${totalUnreadCount}${hasUnknownCounts ? "+" : ""}`
    : undefined;
  const mailLabel = totalUnreadCount > 0
    ? t(hasUnknownCounts
      ? totalUnreadCount === 1 ? "Mail — at least {count} unread message in all inboxes" : "Mail — at least {count} unread messages in all inboxes"
      : totalUnreadCount === 1 ? "Mail — {count} unread message in all inboxes" : "Mail — {count} unread messages in all inboxes", { count: totalUnreadCount })
    : t("Mail");

  const toggleTheme = useCallback((event: NavButtonClickEvent) => {
    const next = resolvedTheme === "dark" ? "light" : "dark";
    runThemeSpreadTransition({
      mode: effectiveAnimationMode,
      trigger: "explicit",
      origin: { x: event.clientX, y: event.clientY },
      applyTheme: () => setTheme(next),
      nextTheme: next,
    });
    writeStoredPreference(THEME_STORAGE_KEY, next);
    updatePrefs.mutate({ theme: next });
  }, [effectiveAnimationMode, resolvedTheme, setTheme, updatePrefs]);

  const handleLogout = useCallback(async () => {
    try {
      await apiPost("/auth/logout", {});
    } catch {
      // Even if the API call fails, redirect to login
    }
    router.replace("/");
  }, [router]);

  function goToInbox() {
    clearSearch();
    setActiveFolder("INBOX");
    setViewMode("mail");
  }

  return (
    <Tooltip.Provider delayDuration={400}>
      <nav aria-label={t("Main navigation")} className="relative flex h-full w-14 shrink-0 flex-col items-center overflow-y-auto border-r border-border bg-background py-2 [&>*]:shrink-0">
        {/* Brand */}
        <button
          type="button"
          onClick={goToInbox}
          className="mb-2 flex size-10 items-center justify-center rounded-lg transition-colors hover:bg-sidebar-accent focus-visible:outline-2 focus-visible:outline-primary"
          aria-label={t("Go to inbox")}
          title={brand.appName}
        >
          <span aria-hidden="true" className="flex size-8 items-center justify-center rounded-lg bg-primary text-primary-foreground">
            <Volleyball className="size-6" />
          </span>
        </button>

        <div className="mb-2"><AccountSwitcher compact /></div>

        {/* Top actions */}
        <div className="flex flex-col items-center gap-1">
          <NavButton
            icon={<Mail className="size-5" />}
            label={mailLabel}
            badge={unreadBadge}
            active={viewMode === "mail"}
            onClick={goToInbox}
          />
          <NavButton
            icon={<Mails className="size-5" />}
            label={t("Distribution lists")}
            active={viewMode === "lists"}
            onClick={() => setViewMode("lists")}
          />
          {canManageUsers && <NavButton
            icon={<Users className="size-5" />}
            label={t("Users")}
            active={viewMode === "users"}
            onClick={() => setViewMode("users")}
          />}
          {canManageUsers && <NavButton
            icon={<ShieldCheck className="size-5" />}
            label={t("Login security")}
            active={viewMode === "security"}
            onClick={() => setViewMode("security")}
          />}
        </div>

        {/* Spacer */}
        <div className="flex-1" />

        <ConnectionStatus status={wsStatus} failCount={wsFailCount} />

        <NavButton
          icon={<span className="text-[11px] font-semibold">{language.toUpperCase()}</span>}
          label={t(language === "en" ? "Switch to French" : "Switch to English")}
          onClick={() => setLanguage(language === "en" ? "fr" : "en")}
        />

        {/* Bottom actions */}
        <div className="flex flex-col items-center gap-1">
          <Tooltip.Root>
            <Tooltip.Trigger asChild>
              <Link href="/help" target="_blank" rel="noopener noreferrer" aria-label={t("Email setup")}
                className="relative flex size-10 items-center justify-center rounded-lg text-sidebar-foreground/70 transition-colors hover:bg-sidebar-foreground/10 hover:text-sidebar-foreground">
                <CircleHelp className="size-5" aria-hidden="true" />
              </Link>
            </Tooltip.Trigger>
            <Tooltip.Portal>
              <Tooltip.Content side="right" sideOffset={8}
                className="rounded-md border border-border bg-popover px-2.5 py-1.5 text-xs font-medium text-popover-foreground shadow-md animate-in fade-in-0 zoom-in-95">
                {t("Email setup")}
              </Tooltip.Content>
            </Tooltip.Portal>
          </Tooltip.Root>
          <NavButton
            icon={<Settings className="size-5" />}
            label={t("Settings")}
            active={viewMode === "settings"}
            onClick={() => setViewMode(viewMode === "settings" ? "mail" : "settings")}
          />
          <NavButton
            icon={
              resolvedTheme === "dark" ? (
                <Sun className="size-5" />
              ) : (
                <Moon className="size-5" />
              )
            }
            label={t(resolvedTheme === "dark" ? "Light mode" : "Dark mode")}
            onClick={toggleTheme}
          />
          <NavButton
            icon={<Keyboard className="size-5" />}
            label={t("Keyboard shortcuts")}
            onClick={() => useUiStore.getState().setShortcutsOpen(true)}
          />
          <NavButton
            icon={<LogOut className="size-5" />}
            label={t("Logout")}
            onClick={handleLogout}
          />
        </div>

      </nav>
    </Tooltip.Provider>
  );
}
