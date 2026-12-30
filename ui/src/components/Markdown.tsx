import { For, createMemo, type Component, type JSX } from 'solid-js';
import { useApp } from '../lib/app';

type Block =
  | { type: 'heading'; level: number; text: string }
  | { type: 'paragraph'; text: string }
  | { type: 'list'; ordered: boolean; items: string[] }
  | { type: 'quote'; text: string }
  | { type: 'code'; text: string };

const MAX_SOURCE_CHARS = 8000;

export function markupToText(input: string): string {
  if (!input) return '';
  const source = input.length > 20000 ? input.slice(0, 20000) : input;
  const withoutImages = source.replace(/!\[([^\]]*)\]\([^)\s]+(?:\s+"[^"]*")?\)/g, '$1');
  if (typeof DOMParser !== 'undefined') {
    const doc = new DOMParser().parseFromString(withoutImages, 'text/html');
    doc.querySelectorAll('script,style,noscript').forEach((node) => node.remove());
    return doc.body.textContent ?? '';
  }
  return withoutImages.replace(/<[^>]+>/g, ' ');
}

function isBlockStart(line: string): boolean {
  return /^\s*(#{1,6}\s+|>|```|~~~|([-*+]|\d+[.)])\s+)/.test(line);
}

function parseBlocks(source: string): Block[] {
  const lines = source.slice(0, MAX_SOURCE_CHARS).replace(/\r\n?/g, '\n').split('\n');
  const blocks: Block[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i] ?? '';
    if (!line.trim()) {
      i += 1;
      continue;
    }
    const fence = line.match(/^\s*(```|~~~)/);
    if (fence) {
      const marker = fence[1] ?? '```';
      i += 1;
      const code: string[] = [];
      while (i < lines.length && !(lines[i] ?? '').trim().startsWith(marker)) {
        code.push(lines[i] ?? '');
        i += 1;
      }
      if (i < lines.length) i += 1;
      blocks.push({ type: 'code', text: code.join('\n') });
      continue;
    }
    const heading = line.match(/^\s*(#{1,6})\s+(.*)$/);
    if (heading) {
      blocks.push({ type: 'heading', level: Math.min(3, (heading[1] ?? '#').length), text: (heading[2] ?? '').trim() });
      i += 1;
      continue;
    }
    const quote = line.match(/^\s*>\s?(.*)$/);
    if (quote) {
      const parts: string[] = [];
      while (i < lines.length) {
        const m = (lines[i] ?? '').match(/^\s*>\s?(.*)$/);
        if (!m) break;
        parts.push(m[1] ?? '');
        i += 1;
      }
      blocks.push({ type: 'quote', text: parts.join(' ').trim() });
      continue;
    }
    const listItem = line.match(/^\s*([-*+]|\d+[.)])\s+(.*)$/);
    if (listItem) {
      const ordered = /\d/.test(listItem[1] ?? '');
      const items: string[] = [];
      while (i < lines.length) {
        const m = (lines[i] ?? '').match(/^\s*([-*+]|\d+[.)])\s+(.*)$/);
        if (!m) break;
        items.push(m[2] ?? '');
        i += 1;
      }
      blocks.push({ type: 'list', ordered, items });
      continue;
    }
    const paragraph: string[] = [];
    while (i < lines.length) {
      const cur = lines[i] ?? '';
      if (!cur.trim() || isBlockStart(cur)) break;
      paragraph.push(cur.trim());
      i += 1;
    }
    if (paragraph.length) blocks.push({ type: 'paragraph', text: paragraph.join(' ') });
  }
  return blocks;
}

function renderInline(text: string, openLink: (url: string) => void): JSX.Element[] {
  const nodes: JSX.Element[] = [];
  const pattern = /(\[([^\]]+)\]\((https?:\/\/[^\s)]+)\))|(\*\*([^*]+)\*\*)|(`([^`]+)`)|(\*([^*\n]+)\*)|(_([^_\n]+)_)/g;
  let last = 0;
  let match: RegExpExecArray | null;
  while ((match = pattern.exec(text)) !== null) {
    if (match.index > last) nodes.push(text.slice(last, match.index));
    if (match[2] !== undefined && match[3]) {
      const url = match[3];
      nodes.push(
        <button type="button" class="md-link" onClick={() => openLink(url)}>
          {match[2]}
        </button>,
      );
    } else if (match[5] !== undefined) {
      nodes.push(<strong>{renderInline(match[5], openLink)}</strong>);
    } else if (match[7] !== undefined) {
      nodes.push(<code>{match[7]}</code>);
    } else if (match[9] !== undefined) {
      nodes.push(<em>{renderInline(match[9], openLink)}</em>);
    } else if (match[11] !== undefined) {
      nodes.push(<em>{renderInline(match[11], openLink)}</em>);
    }
    last = pattern.lastIndex;
  }
  if (last < text.length) nodes.push(text.slice(last));
  return nodes;
}

const Markdown: Component<{ text: string }> = (props) => {
  const app = useApp();
  const blocks = createMemo(() => parseBlocks(props.text ?? ''));

  async function openLink(url: string) {
    try {
      if (!(await app.bridge.open_external_url(url))) window.open(url, '_blank', 'noopener,noreferrer');
    } catch {
      try {
        window.open(url, '_blank', 'noopener,noreferrer');
      } catch {
        /* noop */
      }
    }
  }

  function block(node: Block): JSX.Element {
    switch (node.type) {
      case 'heading': {
        const level = node.level;
        if (level <= 1) return <h4 class="md-h md-h1">{renderInline(node.text, openLink)}</h4>;
        if (level === 2) return <h5 class="md-h md-h2">{renderInline(node.text, openLink)}</h5>;
        return <h6 class="md-h md-h3">{renderInline(node.text, openLink)}</h6>;
      }
      case 'paragraph':
        return <p>{renderInline(node.text, openLink)}</p>;
      case 'list':
        return node.ordered ? (
          <ol>
            <For each={node.items}>{(item) => <li>{renderInline(item, openLink)}</li>}</For>
          </ol>
        ) : (
          <ul>
            <For each={node.items}>{(item) => <li>{renderInline(item, openLink)}</li>}</For>
          </ul>
        );
      case 'quote':
        return <blockquote>{renderInline(node.text, openLink)}</blockquote>;
      case 'code':
        return <pre><code>{node.text}</code></pre>;
      default:
        return null;
    }
  }

  return (
    <div class="md-body">
      <For each={blocks()}>{(node) => block(node)}</For>
    </div>
  );
};

export default Markdown;
