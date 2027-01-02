import type { Locale } from './i18n';
import { AUTO_TRANSLATIONS } from './auto-i18n';
import { AUTO_TRANSLATION_OVERRIDES } from './auto-i18n-overrides';

const SKIP_TAGS = new Set(['SCRIPT', 'STYLE', 'CODE', 'PRE', 'TEXTAREA', 'INPUT']);
const ATTRS = ['placeholder', 'title', 'aria-label', 'alt'];

type Dict = Record<string, string>;

function normalize(value: string): string {
  return value.replace(/\s+/g, ' ').trim();
}

function lookupEntry(table: Dict, text: string): string | null {
  if (table[text] !== undefined) return table[text];
  const escaped = text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  if (escaped !== text && table[escaped] !== undefined) return table[escaped];
  return null;
}

function isSkipped(node: Node): boolean {
  let parent = node.parentElement;
  while (parent) {
    if (SKIP_TAGS.has(parent.tagName)) return true;
    if (parent.getAttribute?.('data-no-translate') !== null) return true;
    parent = parent.parentElement;
  }
  return false;
}

export function createDomTranslator() {
  let locale: Locale = 'en';
  let observer: MutationObserver | null = null;
  const originals = new WeakMap<Node, string>();
  const attrOriginals = new WeakMap<Element, Record<string, string>>();
  let applying = false;

  const merged = new Map<Locale, Dict>();
  const dict = (): Dict => {
    const key = locale as 'ru' | 'es' | 'zh';
    const cached = merged.get(locale);
    if (cached) return cached;
    const table = {
      ...(AUTO_TRANSLATIONS[key] ?? {}),
      ...(AUTO_TRANSLATION_OVERRIDES[locale] ?? {}),
    };
    merged.set(locale, table);
    return table;
  };

  function processText(node: Text) {
    if (isSkipped(node)) return;
    const raw = node.nodeValue ?? '';
    const trimmed = normalize(raw);
    if (!trimmed) return;
    const table = dict();
    let original = originals.get(node);
    if (trimmed !== original) {
      if (lookupEntry(table, trimmed) !== null) {
        originals.set(node, trimmed);
        original = trimmed;
      } else {
        originals.delete(node);
        return;
      }
    }
    if (!original) return;
    const next = lookupEntry(table, original) ?? original;
    if (!next || next === trimmed) return;
    const leading = raw.match(/^\s*/)?.[0] ?? '';
    const trailing = raw.match(/\s*$/)?.[0] ?? '';
    node.nodeValue = leading + next + trailing;
  }

  function processElement(element: Element) {
    if (isSkipped(element)) return;
    const table = dict();
    let stored = attrOriginals.get(element);
    for (const attr of ATTRS) {
      const current = element.getAttribute(attr);
      if (!current) continue;
      const trimmed = normalize(current);
      let original = stored?.[attr];
      if (trimmed !== original) {
        if (lookupEntry(table, trimmed) !== null) {
          if (!stored) {
            stored = {};
            attrOriginals.set(element, stored);
          }
          stored[attr] = trimmed;
          original = trimmed;
        }
      }
      if (!original) continue;
      const next = lookupEntry(table, original);
      if (next && next !== current) element.setAttribute(attr, next);
    }
  }

  function walk(root: Node) {
    if (root.nodeType === Node.TEXT_NODE) {
      processText(root as Text);
      return;
    }
    if (root.nodeType !== Node.ELEMENT_NODE && root.nodeType !== Node.DOCUMENT_NODE) return;
    const element = root as Element;
    if (element.nodeType === Node.ELEMENT_NODE) {
      processElement(element);
      for (const child of Array.from(element.children)) processElement(child);
    }
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    let node: Node | null;
    while ((node = walker.nextNode())) processText(node as Text);
  }

  function ensureObserver() {
    if (observer || typeof MutationObserver === 'undefined') return;
    observer = new MutationObserver((records) => {
      if (applying || locale === 'en') return;
      applying = true;
      try {
        for (const record of records) {
          if (record.type === 'characterData') processText(record.target as Text);
          else if (record.type === 'attributes' && record.target.nodeType === Node.ELEMENT_NODE) processElement(record.target as Element);
          else if (record.type === 'childList') {
            for (const added of Array.from(record.addedNodes)) walk(added);
            if (record.target.nodeType === Node.ELEMENT_NODE) processElement(record.target as Element);
          }
        }
      } finally {
        applying = false;
      }
    });
    observer.observe(document.body, {
      subtree: true,
      childList: true,
      characterData: true,
      attributes: true,
      attributeFilter: ATTRS,
    });
  }

  function apply(next: Locale) {
    locale = next;
    ensureObserver();
    if (typeof document === 'undefined' || !document.body) return;
    if (next === 'en') {
      // Re-render original English text for nodes we translated.
      applying = true;
      try {
        const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
        let node: Node | null;
        while ((node = walker.nextNode())) {
          const key = originals.get(node);
          if (key) {
            const raw = (node as Text).nodeValue ?? '';
            const leading = raw.match(/^\s*/)?.[0] ?? '';
            const trailing = raw.match(/\s*$/)?.[0] ?? '';
            (node as Text).nodeValue = leading + key + trailing;
          }
        }
        for (const element of Array.from(document.body.querySelectorAll('*'))) {
          const stored = attrOriginals.get(element);
          if (!stored) continue;
          for (const [attr, key] of Object.entries(stored)) element.setAttribute(attr, key);
        }
      } finally {
        applying = false;
      }
      return;
    }
    applying = true;
    try {
      walk(document.body);
    } finally {
      applying = false;
    }
  }

  return {
    apply,
    dispose() {
      observer?.disconnect();
      observer = null;
    },
  };
}
