import { For, Show, createMemo, createSignal, type Component } from 'solid-js';
import Icon from './Icon';
import { Button, TextInput } from './ui';

const VersionPicker: Component<{
  id: string;
  value: string;
  valueLabel?: string;
  options: { value: string; label: string }[];
  onChange: (value: string) => void;
  loading: boolean;
  error?: string;
  onRetry: () => void;
  empty: string;
}> = (props) => {
  const [open, setOpen] = createSignal(false);
  const [query, setQuery] = createSignal('');
  let button!: HTMLButtonElement;
  const matches = createMemo(() => props.options.filter((option) => option.label.toLowerCase().includes(query().trim().toLowerCase())));
  return (
    <div class="version-picker" onFocusOut={(event) => {
      if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setOpen(false);
    }}>
      <button ref={button} id={props.id} type="button" class="input version-picker-trigger" aria-expanded={open()} onClick={() => {
        setQuery('');
        setOpen(!open());
      }}>
        {(props.valueLabel ?? props.value) || (props.loading ? 'Loading versions…' : 'Choose version')}
        <Icon name="chevron-down" size={14} />
      </button>
      <Show when={props.error}>
        <div class="version-picker-status" role="status">{props.error} <Button size="sm" onClick={props.onRetry}>Retry</Button></div>
      </Show>
      <Show when={!props.loading && !props.error && !props.options.length}>
        <div class="version-picker-status" role="status">{props.empty}</div>
      </Show>
      <Show when={open() && props.options.length > 0 && !props.loading && !props.error}>
        <div class="version-picker-panel" role="group" aria-label="Available versions">
          <TextInput aria-label="Filter versions" placeholder="Search versions…" value={query()} onInput={(event) => setQuery(event.currentTarget.value)} />
          <div class="version-picker-options">
            <For each={matches()} fallback={<div class="version-picker-status">No matching versions.</div>}>
              {(option) => <button type="button" class="btn btn-sm btn-ghost" aria-pressed={option.value === props.value} onClick={() => {
                props.onChange(option.value);
                button.focus();
                setOpen(false);
              }}>{option.label}</button>}
            </For>
          </div>
        </div>
      </Show>
    </div>
  );
};

export default VersionPicker;
