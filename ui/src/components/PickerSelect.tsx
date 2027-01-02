import { For, Show, createMemo, createSignal, type Component } from 'solid-js';
import Icon from './Icon';

export interface PickerOption {
  value: string;
  label: string;
  description?: string;
  icon?: string | null;
  fallback?: string;
  avatarStyle?: string;
}

/**
 * Custom dropdown that matches the VersionPicker panel styling. Native
 * <select> menus use the OS light popup, which breaks the launcher's dark UI.
 */
const PickerSelect: Component<{
  id?: string;
  ariaLabel: string;
  value: string;
  options: PickerOption[];
  onChange: (value: string) => void;
  placeholder?: string;
  class?: string;
  disabled?: boolean;
}> = (props) => {
  const [open, setOpen] = createSignal(false);
  const selected = createMemo(() => props.options.find((option) => option.value === props.value) ?? null);

  function choose(value: string) {
    if (props.disabled) return;
    props.onChange(value);
    setOpen(false);
  }

  return (
    <div
      class={`version-picker picker-select ${props.class ?? ''}`}
      onFocusOut={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setOpen(false);
      }}
    >
      <button
        id={props.id}
        type="button"
        class="input version-picker-trigger picker-select-trigger"
        aria-label={props.ariaLabel}
        aria-haspopup="listbox"
        aria-expanded={open()}
        disabled={props.disabled}
        onClick={() => !props.disabled && setOpen(!open())}
      >
        <span class="picker-select-trigger-main">
          <Show when={selected()?.icon || selected()?.fallback}>
            <span class="picker-option-avatar" style={selected()?.avatarStyle}>
              <Show when={selected()?.icon} fallback={selected()?.fallback}>
                <img src={selected()!.icon!} alt="" referrerpolicy="no-referrer" />
              </Show>
            </span>
          </Show>
          <span class="picker-select-trigger-label">{selected()?.label ?? props.placeholder ?? 'Choose…'}</span>
        </span>
        <Icon name="chevron-down" size={14} />
      </button>
      <Show when={open()}>
        <div class="picker-select-panel" role="listbox" aria-label={props.ariaLabel}>
          <For each={props.options} fallback={<div class="version-picker-status">No options.</div>}>
            {(option) => (
              <button
                type="button"
                role="option"
                aria-selected={option.value === props.value}
                class="picker-select-option"
                onClick={() => choose(option.value)}
              >
                <Show when={option.icon || option.fallback}>
                  <span class="picker-option-avatar" style={option.avatarStyle}>
                    <Show when={option.icon} fallback={option.fallback}>
                      <img src={option.icon!} alt="" referrerpolicy="no-referrer" loading="lazy" />
                    </Show>
                  </span>
                </Show>
                <span class="picker-option-main">
                  <span class="picker-option-label">{option.label}</span>
                  <Show when={option.description}>
                    <span class="picker-option-desc">{option.description}</span>
                  </Show>
                </span>
                <Show when={option.value === props.value}>
                  <Icon name="check" size={14} class="picker-option-check" />
                </Show>
              </button>
            )}
          </For>
        </div>
      </Show>
    </div>
  );
};

export default PickerSelect;
