// 「修正上一句」编辑框：Enter 确认（在原处替换，或放进剪贴板），Shift+Enter 换行，Esc 取消。
import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { commands, type FixLastView } from "@/bindings";

export const FixLast: React.FC = () => {
  const { t } = useTranslation();
  const [view, setView] = useState<FixLastView | null>(null);
  const [text, setText] = useState("");
  const ref = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    const show = (v: FixLastView | null) => {
      setView(v);
      setText(v?.text ?? "");
    };
    void commands.getFixLast().then(show);
    const unlisten = listen<FixLastView>("spext-fix-open", (e) =>
      show(e.payload),
    );
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  // 点到别处（窗口失去焦点）：当作取消，面板不抢前台，用户可能已经回去打字了
  useEffect(() => {
    if (!view) return;
    const onBlur = () => {
      setTimeout(() => {
        if (!document.hasFocus()) {
          setView(null);
          void commands.cancelFixLast();
        }
      }, 150);
    };
    window.addEventListener("blur", onBlur);
    return () => window.removeEventListener("blur", onBlur);
  }, [view]);

  // 每次打开：光标放到最后
  useEffect(() => {
    const el = ref.current;
    if (!el || !view) return;
    el.focus();
    el.setSelectionRange(el.value.length, el.value.length);
  }, [view]);

  const submit = () => {
    setView(null);
    void commands.submitFixLast(text);
  };
  const cancel = () => {
    setView(null);
    void commands.cancelFixLast();
  };

  return (
    <div className="h-full p-2">
      <div className="h-full flex flex-col gap-2 p-3 rounded-xl border border-line bg-background text-text shadow-lg">
        <textarea
          ref={ref}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing) return;
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              submit();
            } else if (e.key === "Escape") {
              e.preventDefault();
              cancel();
            }
          }}
          aria-label={t("spext.fixLast.title")}
          className="flex-1 w-full resize-none text-sm p-2 bg-transparent border border-line rounded-md focus:outline-none focus:border-logo-primary"
        />
        <p className="text-xs text-ink-3 truncate">
          {view?.can_replace
            ? t("spext.fixLast.hintReplace")
            : t("spext.fixLast.hintCopy", {
                reason: t(
                  `spext.fixLast.reason.${view?.reason ?? "unsupported"}`,
                ),
              })}
        </p>
      </div>
    </div>
  );
};
