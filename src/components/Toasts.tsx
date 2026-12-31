import { AlertCircle, CheckCircle2, Info, X } from "lucide-react";
import { useApp } from "../state/AppContext";

export function Toasts() {
  const { toasts, dismissToast } = useApp();
  if (!toasts.length) return null;
  return (
    <div className="toast-stack" role="status" aria-live="polite">
      {toasts.map((toast) => {
        const Icon = toast.kind === "success" ? CheckCircle2 : toast.kind === "error" ? AlertCircle : Info;
        return (
          <div key={toast.id} className={`toast is-${toast.kind}`}>
            <Icon size={17} />
            <span>{toast.message}</span>
            <button type="button" className="toast-dismiss" aria-label="close" onClick={() => dismissToast(toast.id)}>
              <X size={14} />
            </button>
          </div>
        );
      })}
    </div>
  );
}
