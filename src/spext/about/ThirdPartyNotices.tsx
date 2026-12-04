// 「关于」页的第三方许可证：仓库根目录 THIRD_PARTY_NOTICES.md 的内容（构建时打进前端包），
// 依赖清单和许可证全文太长，链到 GitHub 上的 docs/licenses/。见 docs/m7.md。
import React, { useState } from "react";
import { useTranslation } from "react-i18next";
import ReactMarkdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import { openUrl } from "@tauri-apps/plugin-opener";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { Button } from "@/components/ui/Button";
import { REPO_URL } from "@/spext/branding";
import notices from "../../../THIRD_PARTY_NOTICES.md?raw";

const NOTICES_URL = `${REPO_URL}/blob/main/THIRD_PARTY_NOTICES.md`;

const openLink = (href?: string) => {
  if (href && /^https?:\/\//.test(href)) void openUrl(href);
};

const components: Components = {
  a: ({ href, children }) => (
    <a
      href={href}
      className="text-logo-primary underline"
      onClick={(e) => {
        e.preventDefault();
        openLink(href);
      }}
    >
      {children}
    </a>
  ),
  h1: ({ children }) => (
    <h3 className="mt-2 mb-1 text-base font-semibold">{children}</h3>
  ),
  h2: ({ children }) => (
    <h4 className="mt-3 mb-1 text-sm font-semibold">{children}</h4>
  ),
  h3: ({ children }) => (
    <h5 className="mt-2 mb-1 text-sm font-medium">{children}</h5>
  ),
  p: ({ children }) => <p className="my-1">{children}</p>,
  ul: ({ children }) => <ul className="my-1 list-disc ps-5">{children}</ul>,
  table: ({ children }) => (
    <div className="my-2 overflow-x-auto">
      <table className="border-collapse text-xs">{children}</table>
    </div>
  ),
  th: ({ children }) => (
    <th className="border border-line-strong px-1.5 py-1 text-start font-medium">
      {children}
    </th>
  ),
  td: ({ children }) => (
    <td className="border border-line-strong px-1.5 py-1 align-top">
      {children}
    </td>
  ),
  code: ({ children }) => (
    <code className="rounded bg-background-ui/10 px-1 font-mono text-xs">
      {children}
    </code>
  ),
};

export const ThirdPartyNotices: React.FC = () => {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  return (
    <SettingContainer
      title={t("spext.about.thirdParty.title")}
      description={t("spext.about.thirdParty.description")}
      grouped={true}
      layout="stacked"
    >
      <div className="flex gap-2">
        <Button variant="secondary" size="md" onClick={() => setOpen(!open)}>
          {open
            ? t("spext.about.thirdParty.hide")
            : t("spext.about.thirdParty.show")}
        </Button>
        <Button
          variant="secondary"
          size="md"
          onClick={() => openLink(NOTICES_URL)}
        >
          {t("spext.about.thirdParty.online")}
        </Button>
      </div>
      {open && (
        <div className="mt-3 max-h-96 overflow-auto rounded-md border border-line-strong p-3 text-sm text-ink-2 select-text">
          <ReactMarkdown remarkPlugins={[remarkGfm]} components={components}>
            {notices}
          </ReactMarkdown>
        </div>
      )}
    </SettingContainer>
  );
};
