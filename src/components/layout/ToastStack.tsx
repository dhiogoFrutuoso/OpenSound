import React from "react";
import { AlertCircle, CheckCircle2, Info, X } from "lucide-react";
import { useAppStore } from "../../store/useAppStore";

export const ToastStack: React.FC = () => {
  const toasts = useAppStore((s) => s.toasts);
  const dismissToast = useAppStore((s) => s.dismissToast);

  if (toasts.length === 0) return null;

  return (
    <div
      aria-live="polite"
      className="fixed bottom-16 right-4 z-50 flex flex-col gap-1.5 max-w-sm pointer-events-none"
    >
      {toasts.map((toast) => {
        const accentColor =
          toast.kind === "success"
            ? "bg-signal-green"
            : toast.kind === "error"
            ? "bg-signal-red"
            : "bg-signal-blue";

        const icon =
          toast.kind === "success" ? (
            <CheckCircle2 className="w-3.5 h-3.5 text-signal-green shrink-0 mt-0.5" />
          ) : toast.kind === "error" ? (
            <AlertCircle className="w-3.5 h-3.5 text-signal-red shrink-0 mt-0.5" />
          ) : (
            <Info className="w-3.5 h-3.5 text-signal-blue shrink-0 mt-0.5" />
          );

        return (
          <div
            key={toast.id}
            className="pointer-events-auto relative flex items-start gap-2.5 pl-3.5 pr-2.5 py-2 rounded-[3px] bg-chassis-900 border border-chassis-600 shadow-lg text-[12px] text-ink-primary overflow-hidden"
          >
            <span className={`absolute left-0 top-0 bottom-0 w-[3px] ${accentColor}`} />
            {icon}
            <p className="flex-1 leading-snug">{toast.text}</p>
            <button
              type="button"
              onClick={() => dismissToast(toast.id)}
              aria-label="Fechar notificação"
              className="text-ink-muted hover:text-ink-primary p-0.5"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        );
      })}
    </div>
  );
};
