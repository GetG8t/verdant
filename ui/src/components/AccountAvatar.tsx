import { createMemo, createResource, type Component } from 'solid-js';
import { Avatar } from './ui';
import { useApp } from '../lib/app';
import { useWorkspace } from '../lib/workspace';
import { avatarRevision, getCustomAvatar, resolveAccountAvatar } from '../lib/accountAvatars';
import type { AccountRecord } from '../lib/types';

const AccountAvatar: Component<{ account: AccountRecord; size?: number; tone?: string }> = (props) => {
  const app = useApp();
  const ws = useWorkspace();

  const customAvatar = createMemo(() => {
    avatarRevision();
    return getCustomAvatar(props.account.id);
  });

  const [skinAvatar] = createResource(
    () => ({
      id: props.account.id,
      rev: avatarRevision(),
      skinId: ws.skins()[0]?.id ?? null,
      bridgeKind: app.bridge.kind,
    }),
    (key) => resolveAccountAvatar(app.bridge, key.id, key.skinId),
  );

  return (
    <Avatar
      name={props.account.username}
      size={props.size}
      tone={props.tone ?? (props.account.kind === 'offline' ? 'avatar-amber' : 'avatar-green')}
      src={customAvatar() ?? skinAvatar() ?? null}
    />
  );
};

export default AccountAvatar;
