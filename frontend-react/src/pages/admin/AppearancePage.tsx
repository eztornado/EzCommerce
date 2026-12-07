import { useEffect, useMemo, useState } from 'react';
import {
  IconArrowDown,
  IconArrowUp,
  IconPlus,
  IconTrash,
  IconPencil,
  IconLayoutGrid,
  IconPhoto,
  IconBox,
  IconTextCaption,
  IconTruck,
  IconLink,
  IconEye,
  IconX,
} from '@tabler/icons-react';
import { api } from '../../api/client';
import { AdminPageHeader } from '../../components/admin/ui';
import { t } from '../../i18n';
import { useShop } from '../../store';
import { AVAILABLE_THEMES } from '../../themes';

interface Section {
  id: number;
  type: string;
  name: string;
  sort_order: number;
  status: number;
  theme_code?: string;
  options: any;
}

const TYPES = [
  { value: 'image_carousel', label: 'Image carousel', icon: <IconPhoto size={16} />, hint: 'Hero slider with images and calls to action.' },
  { value: 'product_carousel', label: 'Product carousel', icon: <IconBox size={16} />, hint: 'Horizontal list of products from a filter.' },
  { value: 'category_carousel', label: 'Category carousel', icon: <IconLayoutGrid size={16} />, hint: 'Grid or carousel of catalog categories.' },
  { value: 'static_content', label: 'Static content', icon: <IconTextCaption size={16} />, hint: 'Promotional banner with title, subtitle and button.' },
  { value: 'services_content', label: 'Services content', icon: <IconTruck size={16} />, hint: 'Icons and text highlighting shipping, returns, support…' },
  { value: 'footer_links', label: 'Footer links', icon: <IconLink size={16} />, hint: 'Columns of links rendered in the storefront footer.' },
];

const OPTION_TEMPLATES: Record<string, any> = {
  image_carousel: {
    slides: [
      {
        image: '/storage/hero/hero-1-7d6e9ed2-w1600.jpg',
        title: 'The Autumn Edit',
        subtitle: 'Considered essentials for the season ahead.',
        link: '/products',
        button: { title: 'Shop the collection', link: '/products' },
      },
    ],
  },
  product_carousel: { title: 'New Products', limit: 8, filters: { sort: 'newest' } },
  category_carousel: { title: 'Shop by Category', limit: 8, filters: { parent_id: 1 } },
  static_content: {
    title: 'Get ready for the new season',
    subtitle: 'Up to 30% off selected items',
    button: { title: 'Shop now', link: '/products' },
  },
  services_content: {
    services: [
      { icon: 'truck', title: 'Free shipping', description: 'On all orders over €100' },
      { icon: 'refresh', title: 'Easy returns', description: '30 days to change your mind' },
    ],
  },
  footer_links: {
    columns: [
      { title: 'Quick Links', links: [{ title: 'Home', url: '/' }, { title: 'Shop', url: '/products' }] },
    ],
  },
};

export default function AppearancePage() {
  const locales = useShop((state) => state.context?.locales ?? []);
  const [locale, setLocale] = useState('en');
  // Cada tema tiene su propia composición de home (theme_sections.theme_code,
  // #48): el selector filtra el listado y etiqueta las secciones nuevas.
  const [theme, setTheme] = useState('default');
  const [sections, setSections] = useState<Section[]>([]);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const [editing, setEditing] = useState<Section | null>(null);
  const [creating, setCreating] = useState(false);
  const [form, setForm] = useState({ type: 'image_carousel', name: '', status: 1, options: '{}' });

  const load = async (target = locale, themeCode = theme) => {
    setLoading(true);
    setError('');
    try {
      const query = themeCode ? `?theme=${encodeURIComponent(themeCode)}` : '';
      const data = await api.adminGet(`admin/appearance/sections/list/${target}${query}`);
      setSections(Array.isArray(data) ? data : data?.data ?? []);
    } catch (requestError: any) {
      setError(requestError?.message ?? t('Unable to load the appearance sections.'));
      setSections([]);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    load(locale, theme);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [locale, theme]);

  const openCreate = () => {
    setForm({ type: 'image_carousel', name: '', status: 1, options: JSON.stringify(OPTION_TEMPLATES.image_carousel, null, 2) });
    setCreating(true);
    setEditing(null);
    setError('');
  };

  const openEdit = (section: Section) => {
    setForm({
      type: section.type,
      name: section.name ?? '',
      status: section.status ? 1 : 0,
      options: JSON.stringify(section.options ?? {}, null, 2),
    });
    setEditing(section);
    setCreating(false);
    setError('');
  };

  const closeModal = () => {
    setCreating(false);
    setEditing(null);
  };

  const submit = async () => {
    if (!form.name.trim()) {
      setError(t('The section name is required.'));
      return;
    }
    let options: any;
    try {
      options = JSON.parse(form.options || '{}');
    } catch {
      setError(t('The options must be valid JSON.'));
      return;
    }
    setSaving(true);
    setError('');
    try {
      if (editing) {
        await api.adminPut(`admin/appearance/sections/edit/${editing.id}`, {
          type: form.type,
          name: form.name,
          status: form.status,
          locale,
          options,
        });
        setNotice(t('The section has been updated.'));
      } else {
        await api.adminPost('admin/appearance/sections/store', {
          type: form.type,
          name: form.name,
          status: form.status,
          sort: sections.length + 1,
          locale,
          theme_code: theme,
          options,
        });
        setNotice(t('The section has been created.'));
      }
      closeModal();
      await load();
    } catch (requestError: any) {
      setError(requestError?.message ?? t('Unable to save the section.'));
    } finally {
      setSaving(false);
    }
  };

  const toggle = async (section: Section) => {
    try {
      await api.adminPost(`admin/appearance/sections/status/${section.id}`, { status: section.status ? 0 : 1 });
      await load();
    } catch (requestError: any) {
      setError(requestError?.message ?? t('Unable to update the section status.'));
    }
  };

  const remove = async (section: Section) => {
    if (!window.confirm(`Delete the “${section.name}” section? This cannot be undone.`)) return;
    try {
      await api.adminDelete(`admin/appearance/sections/${section.id}`);
      setNotice(t('The section has been deleted.'));
      await load();
    } catch (requestError: any) {
      setError(requestError?.message ?? t('Unable to delete the section.'));
    }
  };

  const move = async (index: number, direction: -1 | 1) => {
    const next = [...sections];
    const target = index + direction;
    if (target < 0 || target >= next.length) return;
    [next[index], next[target]] = [next[target], next[index]];
    setSections(next);
    try {
      await api.adminPost('admin/appearance/sections/reorder', { order: next.map((section) => section.id) });
    } catch (requestError: any) {
      setError(requestError?.message ?? t('Unable to reorder the sections.'));
      await load();
    }
  };

  const typeMeta = useMemo(() => Object.fromEntries(TYPES.map((type) => [type.value, type])), []);

  const summary = (section: Section) => {
    const options = section.options ?? {};
    if (Array.isArray(options.slides)) return t(options.slides.length === 1 ? '{count} slide' : '{count} slides', { count: options.slides.length });
    if (options.title && section.type === 'static_content') return options.title;
    if (Array.isArray(options.services)) return t('{count} services', { count: options.services.length });
    if (Array.isArray(options.columns)) return t('{count} columns', { count: options.columns.length });
    if (options.limit) return t('Limit {count}', { count: options.limit }) + (options.filters?.sort ? ` · ${options.filters.sort}` : '');
    return t('No options configured');
  };

  return (
    <div>
      <AdminPageHeader
        title={t('Appearance')}
        subtitle={t('Compose the storefront home page from reusable sections, per locale and theme.')}
        actions={
          <>
            <select
              className="admin-input admin-input-inline"
              value={theme}
              onChange={(event) => setTheme(event.target.value)}
              aria-label={t('Theme')}
            >
              {AVAILABLE_THEMES.map((entry) => (
                <option key={entry.code} value={entry.code}>
                  {entry.name}
                </option>
              ))}
            </select>
            <select className="admin-input admin-input-inline" value={locale} onChange={(event) => setLocale(event.target.value)}>
              {(locales.length ? locales : [{ code: 'en', name: 'English' }]).map((entry: any) => (
                <option key={entry.code} value={entry.code}>
                  {entry.name} ({entry.code})
                </option>
              ))}
            </select>
            <button type="button" className="admin-button primary" onClick={openCreate}>
              <IconPlus size={15} /> {t('Create section')}
            </button>
          </>
        }
      />

      {error && <div className="admin-alert danger">{error}</div>}
      {notice && <div className="admin-alert success">{notice}</div>}

      <div className="admin-card">
        <div className="admin-card-head">
          <div>
            <h2 className="admin-card-title">{t('Home page sections')}</h2>
            <p className="admin-card-subtitle">{t('Drag-free ordering: use the arrows to change the position of each section.')}</p>
          </div>
          <span className="admin-pill">{t('{count} sections', { count: sections.length })}</span>
        </div>

        {loading ? (
          <div className="admin-card-pad">
            <div className="admin-skeleton-row" />
            <div className="admin-skeleton-row" />
            <div className="admin-skeleton-row" />
          </div>
        ) : sections.length === 0 ? (
          <div className="admin-empty">
            <h3>{t('No sections for this locale')}</h3>
            <p>{t('Create your first section to start composing the storefront home page.')}</p>
            <button type="button" className="admin-button primary" onClick={openCreate}>
              {t('Create section')}
            </button>
          </div>
        ) : (
          <div className="appearance-list">
            {sections.map((section, index) => {
              const meta = typeMeta[section.type];
              return (
                <div className="appearance-item" key={section.id}>
                  <div className="appearance-order">
                    <button type="button" className="admin-icon-action" onClick={() => move(index, -1)} disabled={index === 0} title={t('Move up')}>
                      <IconArrowUp size={14} />
                    </button>
                    <span>{index + 1}</span>
                    <button type="button" className="admin-icon-action" onClick={() => move(index, 1)} disabled={index === sections.length - 1} title={t('Move down')}>
                      <IconArrowDown size={14} />
                    </button>
                  </div>
                  <span className="appearance-type">{meta?.icon ?? <IconLayoutGrid size={16} />}</span>
                  <div className="appearance-copy">
                    <strong>{section.name}</strong>
                    <span>
                      {meta?.label ? t(meta.label) : section.type} · {summary(section)}
                    </span>
                  </div>
                  <span className={`status-badge ${section.status ? 'green' : 'gray'}`}>{section.status ? t('Active') : t('Inactive')}</span>
                  <div className="admin-row-actions">
                    <button type="button" className="admin-icon-action" onClick={() => toggle(section)} title={section.status ? t('Deactivate') : t('Activate')}>
                      {section.status ? <IconX size={15} /> : <IconEye size={15} />}
                    </button>
                    <button type="button" className="admin-icon-action" onClick={() => openEdit(section)} title={t('Edit')}>
                      <IconPencil size={15} />
                    </button>
                    <button type="button" className="admin-icon-action danger" onClick={() => remove(section)} title={t('Delete')}>
                      <IconTrash size={15} />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>

      <div className="admin-card admin-card-pad" style={{ marginTop: 16 }}>
        <h2 className="admin-card-title">{t('Available section types')}</h2>
        <div className="appearance-types">
          {TYPES.map((type) => (
            <div className="appearance-type-card" key={type.value}>
              <span>{type.icon}</span>
              <strong>{t(type.label)}</strong>
              <p>{t(type.hint)}</p>
              <code>{type.value}</code>
            </div>
          ))}
        </div>
      </div>

      {(creating || editing) && (
        <div className="admin-modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && closeModal()}>
          <div className="admin-modal" style={{ maxWidth: 720 }}>
            <div className="admin-modal-head">
              <div>
                <h2>{editing ? t('Edit section') : t('Create section')}</h2>
                <p>{editing ? t('Update “{name}” for {locale}.', { name: editing.name, locale }) : t('Add a new section to the home page.')}</p>
              </div>
              <button type="button" className="admin-icon-action" onClick={closeModal}>
                <IconX size={16} />
              </button>
            </div>
            <div className="admin-modal-form">
              <label className="admin-field">
                <span className="admin-field-label">{t('Section type')} <em>*</em></span>
                <select
                  className="admin-input"
                  value={form.type}
                  onChange={(event) => {
                    const type = event.target.value;
                    setForm((current) => ({
                      ...current,
                      type,
                      options: JSON.stringify(OPTION_TEMPLATES[type] ?? {}, null, 2),
                    }));
                  }}
                >
                  {TYPES.map((type) => (
                    <option key={type.value} value={type.value}>
                      {t(type.label)}
                    </option>
                  ))}
                </select>
              </label>
              <label className="admin-field">
                <span className="admin-field-label">{t('Name')} <em>*</em></span>
                <input
                  className="admin-input"
                  value={form.name}
                  placeholder={t('Hero slider')}
                  onChange={(event) => setForm((current) => ({ ...current, name: event.target.value }))}
                />
              </label>
              <label className="admin-field">
                <span className="admin-field-label">{t('Status')}</span>
                <select className="admin-input" value={form.status} onChange={(event) => setForm((current) => ({ ...current, status: Number(event.target.value) }))}>
                  <option value={1}>{t('Active')}</option>
                  <option value={0}>{t('Inactive')}</option>
                </select>
              </label>
              <label className="admin-field admin-span-2">
                <span className="admin-field-label">{t('Options (JSON)')}</span>
                <textarea
                  className="admin-input admin-textarea data-transfer-code"
                  rows={16}
                  spellCheck={false}
                  value={form.options}
                  onChange={(event) => setForm((current) => ({ ...current, options: event.target.value }))}
                />
                <span className="admin-field-hint">{t('Stored in')} <code>theme_section_translations.options</code> {t('for the selected locale.')}</span>
              </label>
            </div>
            <div className="admin-modal-actions">
              <button type="button" className="admin-button" onClick={closeModal}>{t('Cancel')}</button>
              <button type="button" className="admin-button primary" onClick={submit} disabled={saving}>
                {saving ? t('Saving…') : editing ? t('Save section') : t('Create section')}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
