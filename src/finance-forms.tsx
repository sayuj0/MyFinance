import { useEffect, useRef, useState } from "react";
import type { FormEvent, ReactNode } from "react";
import { X } from "lucide-react";
import { amountInput, formatAmount, localDate, parseAmount } from "./overview-data";
import { displayError } from "./workspace";
import { frequencies } from "./finance-data";
import type { Money, Schedule } from "./finance-data";

export const fieldText = (values: FormData, key: string) => String(values.get(key) ?? "").trim();
export const fieldChoice = <T extends string>(values: FormData, key: string) => fieldText(values, key) as T;

export function fieldMoney(values: FormData, key: string, label: string): Money {
  const result = parseAmount(fieldText(values, key) || "0");
  if (result === undefined) throw new Error(`${label} must be a nonnegative amount with up to two decimals.`);
  return result;
}

export function moneyDisplay(amount: Money | null | undefined, privateView: boolean) {
  return amount == null ? "—" : privateView ? "••••" : formatAmount(amount);
}

export function Metrics({ values, privateView }: { values: [string, Money | null | undefined][]; privateView: boolean }) {
  return <dl className="finance-metrics">{values.map(([label, value]) => <div key={label}>
    <dt>{label}</dt><dd>{moneyDisplay(value, privateView)}</dd>
  </div>)}</dl>;
}

export function TextField({ name, label, value, required, autoFocus }: {
  name: string; label: string; value?: string; required?: boolean; autoFocus?: boolean;
}) {
  return <label className="field">{label}<input name={name} defaultValue={value} maxLength={120}
    required={required} autoFocus={autoFocus} /></label>;
}

export function MoneyField({ name, label, value, required }: { name: string; label: string; value?: Money | null; required?: boolean }) {
  return <label className="field">{label}<input name={name} inputMode="decimal" maxLength={18}
    defaultValue={value == null ? "" : amountInput(value)} placeholder={required ? undefined : "0.00"} required={required} /></label>;
}

export function DateField({ name, label, value, required, readOnly }: {
  name: string; label: string; value?: string | null; required?: boolean; readOnly?: boolean;
}) {
  return <label className="field">{label}<input type="date" name={name} min="1900-01-01" max="2199-12-31"
    defaultValue={value ?? undefined} required={required} readOnly={readOnly} /></label>;
}

export function ChoiceField({ name, label, choices, value, disabled, onChange }: {
  name: string; label: string; choices: Record<string, string>; value?: string; disabled?: boolean;
  onChange?: (value: string) => void;
}) {
  return <label className="field">{label}<select name={name} defaultValue={value} disabled={disabled}
    onChange={(event) => onChange?.(event.target.value)}>
    {Object.entries(choices).map(([key, label]) => <option key={key} value={key}>{label}</option>)}
  </select></label>;
}

export function ScheduleFields({ schedule, firstLabel, initialDate, frequencyLabel = "Frequency" }: {
  schedule?: Schedule; firstLabel: string; initialDate?: string; frequencyLabel?: string;
}) {
  const [frequency, setFrequency] = useState(schedule?.frequency ?? "monthly");
  return <>
    <ChoiceField name="frequency" label={frequencyLabel} choices={frequencies} value={frequency}
      onChange={(value) => setFrequency(value as Schedule["frequency"])} />
    <DateField name="firstDue" label={firstLabel} value={schedule?.firstDue ?? initialDate ?? localDate()} required />
    {frequency === "semimonthly" && <label className="field">Second day of the month
      <input type="number" name="secondDay" min={2} max={31} required defaultValue={schedule?.secondDay ?? 31} />
    </label>}
  </>;
}

export function readSchedule(values: FormData): Schedule {
  const frequency = fieldChoice<Schedule["frequency"]>(values, "frequency");
  return { frequency, firstDue: fieldText(values, "firstDue"), secondDay: frequency === "semimonthly" ? Number(values.get("secondDay")) : null };
}

export function FinanceDialog({ title, close, submit, children, preview, previewLabel = "Preview estimate", confirmLabel = "Save", danger = false }: {
  title: string; close: () => void; submit?: (values: FormData) => Promise<void>; children: ReactNode;
  preview?: (values: FormData) => Promise<void>; previewLabel?: string; confirmLabel?: string; danger?: boolean;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const busy = useRef(false);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string>();
  useEffect(() => { dialog.current?.showModal(); }, []);

  async function process(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy.current) return;
    const values = new FormData(event.currentTarget);
    const trigger = (event.nativeEvent as SubmitEvent).submitter as HTMLButtonElement | null;
    const simulate = trigger?.value === "preview" && preview;
    busy.current = true;
    setPending(true);
    setError(undefined);
    try {
      if (simulate) await simulate(values);
      else if (submit) { await submit(values); close(); }
    } catch (failure) { setError(failure instanceof Error ? failure.message : displayError(failure)); }
    finally { busy.current = false; setPending(false); }
  }

  return <dialog ref={dialog} className="modal finance-dialog" aria-label={title}
    onCancel={(event) => { event.preventDefault(); if (!busy.current) close(); }}>
    <div className="finance-dialog-heading"><h2>{title}</h2>
      <button className="icon-button" aria-label="Close dialog" onClick={close} disabled={pending}><X size={18} /></button></div>
    <form onSubmit={(event) => void process(event)}>
      <fieldset className="finance-dialog-body" disabled={pending}>{children}</fieldset>
      {error && <p className="feedback dangerous" role="alert">{error}</p>}
      <div className="actions finance-dialog-actions">
        <button type="button" className="action" onClick={close} disabled={pending}>{submit ? "Cancel" : "Close"}</button>
        {preview && <button className="action" type="submit" value="preview" disabled={pending}>{previewLabel}</button>}
        {submit && <button className={"action " + (danger ? "remove-action" : "primary")} disabled={pending}>
          {pending ? "Working…" : confirmLabel}
        </button>}
      </div>
    </form>
  </dialog>;
}

export type Remove = (title: string, description: string, action: () => Promise<void>) => void;
