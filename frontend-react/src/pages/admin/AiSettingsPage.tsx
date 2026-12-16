import { useCallback, useEffect, useState } from 'react';
import { api } from '../../api/client';
import { AdminCard, AdminField, AdminPageHeader } from '../../components/admin/ui';
import { t } from '../../i18n';

// Ajustes > IA (#79): conexión LLM (OpenAI-compatible o planes «coding plan»
// con formato Anthropic), test de conexión y interruptor del agente. El gate
// de visibilidad vive en el backend (GET admin/settings/ai/status) y lo
// consumirá el chat flotante (#81).

interface AiConnection {
  api_format: string;
  base_url: string;
  model: string;
  plan: string;
  enabled: boolean;
  has_api_key: boolean;
  api_key_masked: string;
  tested: boolean;
  last_test_ok: boolean;
  last_test_at: string;
}

interface AiStatus {
  visible: boolean;
  enabled: boolean;
  has_config: boolean;
  tested_ok: boolean;
}

const API_FORMATS = [
  { value: 'openai', label: 'OpenAI-compatible' },
  { value: 'anthropic', label: 'Anthropic-compatible (coding plans)' },
];

export function AiSettingsPage() {
  const [connection, setConnection] = useState<AiConnection | null>(null);
  const [status, setStatus] = useState<AiStatus | null>(null);
  const [form, setForm] = useState({
    api_format: 'openai',
    base_url: '',
    model: '',
    plan: '',
    api_key: '',
    enabled: false,
  });
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);
  const [notice, setNotice] = useState<{ kind: 'success' | 'danger'; text: string } | null>(null);
  const [formError, setFormError] = useState<string | null>(null);

  const loadStatus = useCallback(async () => {
    try {
      setStatus(await api.adminGet('admin/settings/ai/status'));
    } catch {
      /* sin estado no bloqueamos la página */
    } finally {
      // El chat flotante (#81) escucha este evento para mostrarse/ocultarse
      // al momento de cambiar el interruptor o el resultado del test.
      window.dispatchEvent(new Event('ai-agent-status'));
    }
  }, []);

  useEffect(() => {
    void (async () => {
      try {
        const saved: AiConnection = await api.adminGet('admin/settings/ai');
        setConnection(saved);
        setForm({
          api_format: saved.api_format || 'openai',
          base_url: saved.base_url || '',
          model: saved.model || '',
          plan: saved.plan || '',
          api_key: '',
          enabled: saved.enabled,
        });
      } catch (error: any) {
        setNotice({ kind: 'danger', text: error?.message ?? 'Unable to load the AI connection.' });
      } finally {
        setLoading(false);
        void loadStatus();
      }
    })();
  }, [loadStatus]);

  const payload = () => ({
    api_format: form.api_format,
    base_url: form.base_url,
    model: form.model,
    plan: form.plan,
    enabled: form.enabled,
    // La clave solo se envía si el admin escribe una nueva: vacía conserva.
    ...(form.api_key ? { api_key: form.api_key } : {}),
  });

  const save = async (): Promise<boolean> => {
    setSaving(true);
    setNotice(null);
    setFormError(null);
    try {
      const saved: AiConnection = await api.adminPost('admin/settings/ai', payload());
      setConnection(saved);
      setForm((current) => ({ ...current, api_key: '' }));
      await loadStatus();
      return true;
    } catch (error: any) {
      const errors = error?.errors
        ? Object.values(error.errors as Record<string, string[]>).flat().join(' ')
        : null;
      setFormError(errors || error?.message || 'Unable to save the AI connection.');
      return false;
    } finally {
      setSaving(false);
    }
  };

  const test = async () => {
    // El test del backend opera sobre la conexión guardada: guardar primero.
    if (!(await save())) return;
    setTesting(true);
    setNotice(null);
    try {
      const result = await api.adminPost('admin/settings/ai/test');
      if (result?.ok) {
        setNotice({
          kind: 'success',
          text: `Connection OK (${result.latency_ms} ms). Provider replied: "${result.reply}"`,
        });
      } else {
        setNotice({ kind: 'danger', text: result?.error ?? 'The connection test failed.' });
      }
      await loadStatus();
    } catch (error: any) {
      setNotice({ kind: 'danger', text: error?.message ?? 'The connection test failed.' });
    } finally {
      setTesting(false);
    }
  };

  // El interruptor guarda al momento PERO solo toca `enabled`: reenviar el
  // formulario persistiría campos a medio escribir e invalidaría el último
  // test en silencio (hallazgo review Kody del PR #82).
  const toggleEnabled = async () => {
    const next = !form.enabled;
    setForm((current) => ({ ...current, enabled: next }));
    setSaving(true);
    setNotice(null);
    try {
      const saved: AiConnection = await api.adminPost('admin/settings/ai', { enabled: next });
      setConnection(saved);
      await loadStatus();
    } catch (error: any) {
      setForm((current) => ({ ...current, enabled: !next }));
      setNotice({ kind: 'danger', text: error?.message ?? 'Unable to change the agent switch.' });
    } finally {
      setSaving(false);
    }
  };

  const statusText = () => {
    if (!status) return '';
    if (status.visible) return t('The AI agent is enabled: the connection is configured, tested and switched on.');
    if (!status.has_config) return t('The agent is hidden: the LLM connection is not configured yet.');
    if (!status.tested_ok) return t('The agent is hidden: run a successful connection test first.');
    if (!status.enabled) return t('The agent is hidden: it is switched off.');
    return t('The agent is hidden.');
  };

  return (
    <div>
      <AdminPageHeader
        title="AI"
        subtitle="LLM connection (OpenAI-compatible or coding plans), connection test and the admin AI agent switch."
      />

      {notice && <div className={`admin-alert ${notice.kind}`}>{notice.text}</div>}
      {formError && <div className="admin-alert danger">{formError}</div>}
      {!loading && status && (
        <div className={`admin-alert ${status.visible ? 'success' : 'warning'}`}>{statusText()}</div>
      )}

      <AdminCard title="LLM connection">
        <div className="admin-form-grid">
          <AdminField label="API format" hint="Coding plans (GLM, Qwen, Kimi…) usually expose an OpenAI or Anthropic compatible endpoint." required>
            <select
              className="admin-input"
              value={form.api_format}
              onChange={(event) => setForm((current) => ({ ...current, api_format: event.target.value }))}
            >
              {API_FORMATS.map((format) => (
                <option key={format.value} value={format.value}>
                  {t(format.label)}
                </option>
              ))}
            </select>
          </AdminField>

          <AdminField
            label="Base URL"
            hint={
              form.api_format === 'anthropic'
                ? 'Prefix without /v1/messages, e.g. https://open.bigmodel.cn/api/anthropic'
                : 'Prefix without /chat/completions, e.g. https://api.openai.com/v1'
            }
            required
          >
            <input
              className="admin-input"
              type="text"
              value={form.base_url}
              placeholder="https://api.openai.com/v1"
              onChange={(event) => setForm((current) => ({ ...current, base_url: event.target.value }))}
            />
          </AdminField>

          <AdminField
            label="API key"
            hint={
              connection?.has_api_key
                ? `Saved key: ${connection.api_key_masked}. Leave empty to keep it.`
                : 'Write-only: it is never shown again after saving.'
            }
            required={false}
          >
            <input
              className="admin-input"
              type="password"
              autoComplete="new-password"
              value={form.api_key}
              placeholder={connection?.has_api_key ? '••••••••' : 'sk-…'}
              onChange={(event) => setForm((current) => ({ ...current, api_key: event.target.value }))}
            />
          </AdminField>

          <AdminField label="Model" hint="Model identifier sent to the provider, e.g. gpt-4o-mini or glm-4.7." required>
            <input
              className="admin-input"
              type="text"
              value={form.model}
              placeholder="gpt-4o-mini"
              onChange={(event) => setForm((current) => ({ ...current, model: event.target.value }))}
            />
          </AdminField>

          <AdminField label="Plan (optional)" hint="Informative label of the subscription plan, e.g. GLM Coding Plan.">
            <input
              className="admin-input"
              type="text"
              value={form.plan}
              placeholder="GLM Coding Plan"
              onChange={(event) => setForm((current) => ({ ...current, plan: event.target.value }))}
            />
          </AdminField>
        </div>

        <p className="admin-muted admin-small" style={{ marginTop: 18 }}>
          {t('Changing the connection invalidates the last test: run the test again to keep the agent visible.')}
        </p>
      </AdminCard>

      <AdminCard
        title="Agent"
        actions={
          <>
            <button type="button" className="admin-button" onClick={test} disabled={saving || testing || loading}>
              {testing ? t('Testing…') : t('Test connection')}
            </button>
            <button type="button" className="admin-button primary" onClick={save} disabled={saving || testing || loading}>
              {saving ? t('Saving…') : t('Save connection')}
            </button>
          </>
        }
      >
        <div className="admin-field">
          <span className="admin-field-label">{t('Enable agent')}</span>
          <button
            type="button"
            className="admin-switch"
            data-on={form.enabled}
            aria-pressed={form.enabled}
            disabled={loading || saving || testing}
            onClick={toggleEnabled}
          >
            <span className="admin-switch-knob" />
          </button>
          <span className="admin-field-hint">
            {t('The floating chat only appears with a valid connection, a passed test and this switch on.')}
          </span>
        </div>
        {connection?.tested && (
          <p className="admin-muted admin-small" style={{ marginTop: 12 }}>
            {t('Last test')}: {connection.last_test_ok ? t('passed') : t('failed')}
            {connection.last_test_at ? ` — ${connection.last_test_at}` : ''}
          </p>
        )}
      </AdminCard>
    </div>
  );
}
