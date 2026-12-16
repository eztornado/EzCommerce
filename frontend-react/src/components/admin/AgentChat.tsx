import { useCallback, useEffect, useRef, useState } from 'react';
import {
  IconBubble,
  IconClock,
  IconPaperclip,
  IconPlus,
  IconSend,
  IconX,
  IconTool,
} from '@tabler/icons-react';
import { api, apiUrl } from '../../api/client';
import { t } from '../../i18n';

// Chat flotante del agente IA en el panel (épica #78, issue #81). El botón
// solo aparece cuando el gate del backend lo dice (GET admin/settings/ai/
///status: conexión probada + interruptor activo); nunca es una decisión local.

interface AgentStatus {
  visible: boolean;
  enabled: boolean;
  has_config: boolean;
  tested_ok: boolean;
}

interface ChatRow {
  id: number;
  title: string | null;
  updated_at: string | null;
}

interface MessageRow {
  id: number;
  role: 'user' | 'assistant' | 'tool';
  content: string | null;
  attachments: string | null;
  tool_name: string | null;
}

interface PendingImage {
  name: string;
  mime: string;
  data: string; // base64 sin cabecera
  preview: string; // data URL para la miniatura
}

const STATUS_EVENT = 'ai-agent-status';

// Los adjuntos viven tras autenticación (endpoint del chat, review PR #84):
// se descargan con el token admin y se muestran como blob URLs.
const imageBlobCache = new Map<string, string>();

function AgentImage({ url, className, alt }: { url: string; className?: string; alt: string }) {
  const [src, setSrc] = useState<string | undefined>(() => imageBlobCache.get(url));

  useEffect(() => {
    let alive = true;
    const cached = imageBlobCache.get(url);
    if (cached) {
      setSrc(cached);
      return () => {
        alive = false;
      };
    }
    fetch(apiUrl(url), {
      headers: { Authorization: `Bearer ${localStorage.getItem('admin_token') ?? ''}` },
    })
      .then((response) => {
        if (!response.ok) throw new Error(String(response.status));
        return response.blob();
      })
      .then((blob) => {
        // No crear el object URL si el componente ya se desmontó (review
        // PR #84 r2): sin blobs filtrados por cargas canceladas. El cache
        // se revoca completo al desmontar el widget (ver efecto de abajo).
        if (!alive) return;
        const objectUrl = URL.createObjectURL(blob);
        imageBlobCache.set(url, objectUrl);
        setSrc(objectUrl);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [url]);

  if (!src) return null;
  return <img className={className} src={src} alt={alt} />;
}

export function AgentChat() {
  const [status, setStatus] = useState<AgentStatus | null>(null);
  const [open, setOpen] = useState(false);
  const [view, setView] = useState<'chat' | 'history'>('chat');
  const [chats, setChats] = useState<ChatRow[]>([]);
  const [chatId, setChatId] = useState<number | null>(null);
  const [messages, setMessages] = useState<MessageRow[]>([]);
  const [input, setInput] = useState('');
  const [images, setImages] = useState<PendingImage[]>([]);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const scrollerRef = useRef<HTMLDivElement | null>(null);
  const fileRef = useRef<HTMLInputElement | null>(null);

  const loadStatus = useCallback(async () => {
    try {
      setStatus(await api.adminGet('admin/settings/ai/status'));
    } catch {
      /* el widget simplemente no se muestra sin estado */
    }
  }, []);

  useEffect(() => {
    void loadStatus();
    const handler = () => void loadStatus();
    window.addEventListener(STATUS_EVENT, handler);
    return () => window.removeEventListener(STATUS_EVENT, handler);
  }, [loadStatus]);

  // Al desmontar el widget (salida del panel / logout) se revocan los blobs
  // cacheados: nada de imágenes queda accesible en memoria (review PR #84 r2).
  useEffect(() => {
    return () => {
      imageBlobCache.forEach((objectUrl) => URL.revokeObjectURL(objectUrl));
      imageBlobCache.clear();
    };
  }, []);

  useEffect(() => {
    const scroller = scrollerRef.current;
    if (scroller) scroller.scrollTop = scroller.scrollHeight;
  }, [messages, sending]);

  const loadChats = useCallback(async () => {
    try {
      setChats(await api.adminGet('admin/agent/chats'));
    } catch {
      setChats([]);
    }
  }, []);

  const openPanel = () => {
    setOpen(true);
    setView('chat');
    void loadChats();
    void loadStatus();
  };

  const openChat = async (id: number) => {
    try {
      const rows: MessageRow[] = await api.adminGet(`admin/agent/chats/${id}`);
      setChatId(id);
      setMessages(rows);
      setImages([]);
      setError(null);
      setView('chat');
    } catch (loadError: any) {
      setError(loadError?.message ?? 'Unable to load the chat.');
    }
  };

  const newChat = () => {
    setChatId(null);
    setMessages([]);
    setImages([]);
    setError(null);
    setView('chat');
  };

  const addImages = (files: FileList | null) => {
    if (!files) return;
    Array.from(files)
      .slice(0, 4 - images.length)
      .forEach((file) => {
        if (!file.type.startsWith('image/') || file.size > 4 * 1024 * 1024) return;
        const reader = new FileReader();
        reader.onload = () => {
          const dataUrl = String(reader.result ?? '');
          const data = dataUrl.split(',')[1] ?? '';
          if (!data) return;
          setImages((current) =>
            current.length >= 4
              ? current
              : [...current, { name: file.name, mime: file.type, data, preview: dataUrl }],
          );
        };
        reader.readAsDataURL(file);
      });
  };

  const send = async () => {
    const content = input.trim();
    if (!content && images.length === 0) return;
    setSending(true);
    setError(null);
    // Si el envío falla tras crear el chat, se borra el chat huérfano
    // recién creado para que no quede sin título en el histórico
    // (review PR #84).
    let createdNow: number | null = null;
    try {
      let id = chatId;
      if (!id) {
        const chat: ChatRow = await api.adminPost('admin/agent/chats');
        id = chat.id;
        createdNow = id;
        setChatId(id);
      }
      const payload = {
        content: content || '(images)',
        attachments: images.map((image) => ({ name: image.name, mime: image.mime, data: image.data })),
      };
      const rows: MessageRow[] = await api.adminPost(`admin/agent/chats/${id}/messages`, payload);
      setMessages((current) => [...current, ...rows]);
      setInput('');
      setImages([]);
      void loadChats();
    } catch (sendError: any) {
      if (createdNow) {
        setChatId(null);
        api.adminDelete(`admin/agent/chats/${createdNow}`).catch(() => undefined);
      }
      setError(sendError?.message ?? 'The agent could not answer.');
    } finally {
      setSending(false);
    }
  };

  if (!status?.visible) return null;

  const attachmentsOf = (message: MessageRow) => {
    if (!message.attachments) return [];
    try {
      const parsed = JSON.parse(message.attachments);
      return Array.isArray(parsed) ? parsed : [];
    } catch {
      return [];
    }
  };

  return (
    <>
      {open && (
        <div className="agent-panel" role="dialog" aria-label="AI agent">
          <div className="agent-panel-head">
            {view === 'chat' ? (
              <>
                <span className="agent-panel-title">{t('AI agent')}</span>
                <button type="button" className="agent-icon" title={t('Chats')} onClick={() => setView('history')}>
                  <IconClock size={16} />
                </button>
                <button type="button" className="agent-icon" title={t('New chat')} onClick={newChat}>
                  <IconPlus size={16} />
                </button>
              </>
            ) : (
              <>
                <span className="agent-panel-title">{t('Chats')}</span>
                <button type="button" className="agent-icon" title={t('New chat')} onClick={newChat}>
                  <IconPlus size={16} />
                </button>
              </>
            )}
            <button type="button" className="agent-icon" title={t('Close')} onClick={() => setOpen(false)}>
              <IconX size={16} />
            </button>
          </div>

          {view === 'history' ? (
            <div className="agent-history">
              {chats.length === 0 && <p className="agent-empty">{t('No chats yet.')}</p>}
              {chats.map((chat) => (
                <button key={chat.id} type="button" className="agent-chat-row" onClick={() => void openChat(chat.id)}>
                  <span className="agent-chat-title">{chat.title || t('Chat')} #{chat.id}</span>
                  <span className="agent-chat-date">{chat.updated_at ?? ''}</span>
                </button>
              ))}
            </div>
          ) : (
            <>
              <div className="agent-messages" ref={scrollerRef}>
                {messages.length === 0 && !sending && (
                  <p className="agent-empty">{t('Ask the AI agent about your store: products, orders, invoices, customers…')}</p>
                )}
                {messages.map((message) => {
                  if (message.role === 'tool') {
                    return (
                      <div key={message.id} className="agent-tool-row">
                        <IconTool size={12} /> {t('Tool')}: {message.tool_name}
                      </div>
                    );
                  }
                  // El turno que solo pide herramientas llega sin texto:
                  // no pintamos una burbuja vacía.
                  if (message.role === 'assistant' && !message.content) {
                    return null;
                  }
                  return (
                    <div key={message.id} className={`agent-bubble ${message.role}`}>
                      {attachmentsOf(message).map((attachment: any, index: number) => (
                        <AgentImage
                          key={index}
                          className="agent-thumb"
                          url={attachment.url}
                          alt={attachment.name ?? `image-${index}`}
                        />
                      ))}
                      {message.content && <p>{message.content}</p>}
                    </div>
                  );
                })}
                {sending && <div className="agent-bubble assistant agent-typing">{t('Thinking…')}</div>}
                {error && <div className="agent-error">{error}</div>}
              </div>

              {images.length > 0 && (
                <div className="agent-previews">
                  {images.map((image, index) => (
                    <button
                      key={index}
                      type="button"
                      className="agent-preview"
                      title={t('Remove')}
                      onClick={() => setImages((current) => current.filter((_, i) => i !== index))}
                    >
                      <img src={image.preview} alt={image.name} />
                      <span className="agent-preview-x">×</span>
                    </button>
                  ))}
                </div>
              )}

              <div className="agent-composer">
                <button
                  type="button"
                  className="agent-icon"
                  title={t('Attach images')}
                  onClick={() => fileRef.current?.click()}
                >
                  <IconPaperclip size={16} />
                </button>
                <input
                  ref={fileRef}
                  type="file"
                  accept="image/png,image/jpeg,image/webp,image/gif"
                  multiple
                  hidden
                  onChange={(event) => {
                    addImages(event.target.files);
                    event.target.value = '';
                  }}
                />
                <textarea
                  className="agent-input"
                  rows={2}
                  placeholder={t('Ask the AI agent about your store…')}
                  value={input}
                  onChange={(event) => setInput(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === 'Enter' && !event.shiftKey) {
                      event.preventDefault();
                      void send();
                    }
                  }}
                />
                <button
                  type="button"
                  className="agent-send"
                  title={t('Send')}
                  disabled={sending || (!input.trim() && images.length === 0)}
                  onClick={() => void send()}
                >
                  <IconSend size={16} />
                </button>
              </div>
            </>
          )}
        </div>
      )}

      <button type="button" className="agent-fab" title={t('AI agent')} onClick={() => (open ? setOpen(false) : openPanel())}>
        {open ? <IconX size={22} /> : <IconBubble size={22} />}
      </button>
    </>
  );
}
