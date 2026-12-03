// 历史里每条的语音翻译记录（后端 get_history_translation），按录音文件名缓存。
import { useEffect, useState } from "react";
import { commands, type TranslationRecord } from "@/bindings";

const cache = new Map<string, TranslationRecord | null>();
const pending = new Map<string, Promise<TranslationRecord | null>>();

const fetchRecord = (fileName: string) => {
  let p = pending.get(fileName);
  if (!p) {
    p = commands
      .getHistoryTranslation(fileName)
      .catch(() => null)
      .then((r) => {
        cache.set(fileName, r);
        pending.delete(fileName);
        return r;
      });
    pending.set(fileName, p);
  }
  return p;
};

/** 这条历史的翻译记录；还没读到或不是翻译模式为 null。 */
export const useHistoryTranslation = (
  fileName: string,
): TranslationRecord | null => {
  const [record, setRecord] = useState<TranslationRecord | null>(
    cache.get(fileName) ?? null,
  );
  useEffect(() => {
    if (cache.has(fileName)) {
      setRecord(cache.get(fileName) ?? null);
      return;
    }
    let alive = true;
    void fetchRecord(fileName).then((r) => {
      if (alive) setRecord(r);
    });
    return () => {
      alive = false;
    };
  }, [fileName]);
  return record;
};
