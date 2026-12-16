//! All API routes, mounted under `API_PREFIX` (`/api` by default).
//! Shop endpoints keep the Bagisto paths; admin endpoints live under
//! `/api/admin` (the Blade admin is replaced by the Flutter panel).

use larust_http::{Route, Router};

use crate::controllers::{
    AdminAppearanceController, AdminAuthController, AdminCartRuleController,
    AdminCatalogController, AdminCatalogRuleController, AdminCmsController,
    AdminCommunicationController, AdminCustomerController, AdminDashboardController,
    AdminDataTransferController, AdminReportingController, AdminSalesController,
    AdminSeoController, AdminSettingController, AgentController, AgenticController, AuthController,
    CartController, CategoryController, CheckoutController, CoreController, CustomerController,
    DocsController, McpController, ProductController, RmaGdprController, StripeController,
};

pub fn routes() -> Router {
    // ------------------------------------------------------------------
    // Shop core
    // ------------------------------------------------------------------
    Route::get("/storage/{folder}/{file}", CoreController::storage)
        .post("/admin/upload", CoreController::upload)
        .get("/core/context", CoreController::context)
        .get("/core/home", CoreController::home)
        .get("/core/countries", CoreController::countries)
        .get("/core/states", CoreController::states)
        .get("/core/currencies", CoreController::currencies)
        .post(
            "/newsletter/subscribe",
            CoreController::newsletter_subscribe,
        )
        .get("/docs", DocsController::swagger_ui)
        .get("/docs/openapi.json", DocsController::openapi)
        .get("/openapi.json", DocsController::openapi)
        // Navegación agéntica (#40): llms.txt y manifiesto ARD. nginx mapea
        // las rutas raíz del dominio a estos endpoints.
        .get("/llms.txt", AgenticController::llms_txt)
        .get("/ai-catalog.json", AgenticController::ai_catalog)
        .get("/.well-known/ard.json", AgenticController::ai_catalog)
        .get(
            "/.well-known/ai-catalog.json",
            AgenticController::ai_catalog,
        )
        .post("/mcp", McpController::handle)
        .post("/mcp/public", McpController::handle_public)
        .post("/webhooks/stripe", StripeController::webhook)
        // ------------------------------------------------------------------
        // Categories
        // ------------------------------------------------------------------
        .get("/categories", CategoryController::index)
        .get("/categories/tree", CategoryController::tree)
        .get("/categories/attributes", CategoryController::attributes)
        .get(
            "/categories/attributes/{id}/options",
            CategoryController::attribute_options,
        )
        .get("/categories/max-price/{id}", CategoryController::max_price)
        .get("/categories/{id}", CategoryController::show)
        // ------------------------------------------------------------------
        // Products
        // ------------------------------------------------------------------
        .get("/products", ProductController::index)
        .get("/products/{id}/related", ProductController::related)
        .get("/products/{id}/up-sell", ProductController::up_sell)
        .get("/products/{id}", ProductController::show)
        .get("/product/{id}/reviews", ProductController::reviews)
        .post("/product/{id}/review", ProductController::store_review)
        // ------------------------------------------------------------------
        // Customer auth + account
        // ------------------------------------------------------------------
        .post("/customer/login", AuthController::login)
        .post("/customer/register", AuthController::register)
        .post("/customer/logout", AuthController::logout)
        .get("/customer/get", AuthController::get)
        .get("/customer/refresh", AuthController::refresh)
        .put("/customer/profile", AuthController::update_profile)
        .post("/customer/forgot-password", AuthController::forgot_password)
        .post("/customer/reset-password", AuthController::reset_password)
        .get("/customer/addresses", CustomerController::addresses)
        .post("/customer/addresses", CustomerController::store_address)
        .put(
            "/customer/addresses/edit/{id}",
            CustomerController::update_address,
        )
        .patch(
            "/customer/addresses/default/{id}",
            CustomerController::make_default,
        )
        .delete(
            "/customer/addresses/{id}",
            CustomerController::delete_address,
        )
        .get("/customer/wishlist", CustomerController::wishlist)
        .post("/customer/wishlist", CustomerController::add_to_wishlist)
        .post(
            "/customer/wishlist/{id}/move-to-cart",
            CustomerController::move_to_cart,
        )
        .delete(
            "/customer/wishlist/all",
            CustomerController::remove_wishlist,
        )
        .delete(
            "/customer/wishlist/{id}",
            CustomerController::remove_wishlist,
        )
        .get("/customer/compare-items", CustomerController::compare_items)
        .post(
            "/customer/compare-items",
            CustomerController::add_to_compare,
        )
        .delete(
            "/customer/compare-items/all",
            CustomerController::remove_compare,
        )
        .delete(
            "/customer/compare-items",
            CustomerController::remove_compare,
        )
        .get("/customer/orders", CustomerController::orders)
        .get("/customer/orders/{id}", CustomerController::order_detail)
        .post(
            "/customer/orders/{id}/cancel",
            CustomerController::cancel_order,
        )
        .post("/customer/orders/{id}/reorder", CustomerController::reorder)
        .post("/customer/rma/store", RmaGdprController::store_rma)
        .get("/customer/rma", RmaGdprController::my_rmas)
        .get("/customer/rma/view/{id}", RmaGdprController::view_rma)
        .post(
            "/customer/gdpr/request",
            RmaGdprController::store_gdpr_request,
        )
        .get("/customer/gdpr", RmaGdprController::my_gdpr_requests)
        .get(
            "/customer/gdpr/view/{id}",
            RmaGdprController::view_gdpr_export,
        )
        // ------------------------------------------------------------------
        // Cart + checkout
        // ------------------------------------------------------------------
        .get("/checkout/cart", CartController::get)
        .post("/checkout/cart", CartController::add)
        .put("/checkout/cart", CartController::update)
        .delete("/checkout/cart", CartController::destroy)
        .delete("/checkout/cart/selected", CartController::remove_selected)
        .post(
            "/checkout/cart/move-to-wishlist",
            CartController::move_to_wishlist,
        )
        .post("/checkout/cart/coupon", CartController::apply_coupon)
        .delete("/checkout/cart/coupon", CartController::remove_coupon)
        .post(
            "/checkout/cart/estimate-shipping-methods",
            CartController::estimate_shipping,
        )
        .get("/checkout/cart/cross-sell", CartController::cross_sell)
        .get("/checkout/onepage/summary", CheckoutController::summary)
        .post(
            "/checkout/onepage/addresses",
            CheckoutController::save_addresses,
        )
        .get(
            "/checkout/onepage/shipping-methods",
            CheckoutController::shipping_methods,
        )
        .post(
            "/checkout/onepage/shipping-methods",
            CheckoutController::save_shipping_method,
        )
        .get(
            "/checkout/onepage/payment-methods",
            CheckoutController::payment_methods,
        )
        .post(
            "/checkout/onepage/payment-methods",
            CheckoutController::save_payment_method,
        )
        .post("/checkout/onepage/orders", CheckoutController::store_order)
        .get(
            "/checkout/onepage/success/{order_id}",
            CheckoutController::success,
        )
        .get(
            "/checkout/onepage/stripe/verify/{order_id}",
            StripeController::verify,
        )
        .get(
            "/checkout/onepage/stripe/cancel/{order_id}",
            StripeController::cancel,
        )
        // ------------------------------------------------------------------
        // Admin
        // ------------------------------------------------------------------
        .post("/admin/login", AuthController::admin_login)
        .post("/admin/logout", AuthController::admin_logout)
        .get("/admin/me", AuthController::admin_me)
        .get("/admin/acl", AdminAuthController::acl)
        .get("/admin/dashboard/stats", AdminDashboardController::stats)
        // catalog
        .post(
            "/admin/catalog/products",
            AdminCatalogController::products_grid,
        )
        .post(
            "/admin/catalog/products/create",
            AdminCatalogController::store_product,
        )
        .get(
            "/admin/catalog/products/edit/{id}",
            AdminCatalogController::show_product,
        )
        .put(
            "/admin/catalog/products/edit/{id}",
            AdminCatalogController::update_product,
        )
        .delete(
            "/admin/catalog/products/{id}",
            AdminCatalogController::delete_product,
        )
        .post(
            "/admin/catalog/products/mass-delete",
            AdminCatalogController::mass_delete_products,
        )
        .post(
            "/admin/catalog/products/reindex-flats",
            AdminCatalogController::reindex_flats,
        )
        .post(
            "/admin/catalog/products/copy/{id}",
            AdminCatalogController::copy_product,
        )
        .get(
            "/admin/catalog/products/booking/{id}",
            AdminCatalogController::booking_config,
        )
        .post(
            "/admin/catalog/products/booking/{id}",
            AdminCatalogController::store_booking_config,
        )
        .post(
            "/admin/catalog/products/edit/{id}/variants",
            AdminCatalogController::store_variant,
        )
        .delete(
            "/admin/catalog/products/variants/{id}",
            AdminCatalogController::delete_variant,
        )
        .post(
            "/admin/catalog/categories",
            AdminCatalogController::categories_grid,
        )
        .get(
            "/admin/catalog/categories/tree",
            AdminCatalogController::categories_tree,
        )
        .post(
            "/admin/catalog/categories/store",
            AdminCatalogController::store_category,
        )
        .put(
            "/admin/catalog/categories/edit/{id}",
            AdminCatalogController::update_category,
        )
        .delete(
            "/admin/catalog/categories/{id}",
            AdminCatalogController::delete_category,
        )
        .post(
            "/admin/catalog/attributes",
            AdminCatalogController::attributes_grid,
        )
        .get(
            "/admin/catalog/attributes/configurable",
            AdminCatalogController::configurable_attributes,
        )
        .get(
            "/admin/catalog/attributes/all",
            AdminCatalogController::all_attributes,
        )
        .get("/admin/catalog/families", AdminCatalogController::families)
        .post(
            "/admin/catalog/families/store",
            AdminCatalogController::store_family,
        )
        .put(
            "/admin/catalog/families/edit/{id}",
            AdminCatalogController::update_family,
        )
        .delete(
            "/admin/catalog/families/{id}",
            AdminCatalogController::destroy_family,
        )
        .post(
            "/admin/catalog/attributes/store",
            AdminCatalogController::store_attribute,
        )
        .get(
            "/admin/catalog/attributes/edit/{id}",
            AdminCatalogController::show_attribute,
        )
        .put(
            "/admin/catalog/attributes/edit/{id}",
            AdminCatalogController::update_attribute,
        )
        .delete(
            "/admin/catalog/attributes/{id}",
            AdminCatalogController::destroy_attribute,
        )
        // marketing: cart rules
        .post("/admin/marketing/cart-rules", AdminCartRuleController::grid)
        .post(
            "/admin/marketing/cart-rules/store",
            AdminCartRuleController::store,
        )
        .get(
            "/admin/marketing/cart-rules/view/{id}",
            AdminCartRuleController::view,
        )
        .put(
            "/admin/marketing/cart-rules/edit/{id}",
            AdminCartRuleController::update,
        )
        .delete(
            "/admin/marketing/cart-rules/{id}",
            AdminCartRuleController::destroy,
        )
        .post(
            "/admin/marketing/cart-rules/coupons/{id}",
            AdminCartRuleController::generate_coupons,
        )
        .get(
            "/admin/marketing/cart-rules/coupons/{id}",
            AdminCartRuleController::coupons,
        )
        // marketing: catalog rules
        .post(
            "/admin/marketing/catalog-rules",
            AdminCatalogRuleController::grid,
        )
        .get(
            "/admin/marketing/catalog-rules/view/{id}",
            AdminCatalogRuleController::show,
        )
        .post(
            "/admin/marketing/catalog-rules/store",
            AdminCatalogRuleController::store,
        )
        .put(
            "/admin/marketing/catalog-rules/edit/{id}",
            AdminCatalogRuleController::update,
        )
        .delete(
            "/admin/marketing/catalog-rules/{id}",
            AdminCatalogRuleController::destroy,
        )
        .post(
            "/admin/marketing/catalog-rules/reindex",
            AdminCatalogRuleController::reindex,
        )
        // datagrid look-up (filtros relacionales genéricos)
        .get(
            "/admin/datagrid/look-up",
            AdminSalesController::datagrid_look_up,
        )
        // reporting
        .get("/admin/reporting/sales", AdminReportingController::sales)
        .get(
            "/admin/reporting/products",
            AdminReportingController::products,
        )
        .get(
            "/admin/reporting/customers",
            AdminReportingController::customers,
        )
        // data transfer
        .post(
            "/admin/data-transfer/products/export",
            AdminDataTransferController::export_products,
        )
        .get(
            "/admin/data-transfer/export-customers",
            AdminDataTransferController::export_customers,
        )
        .get(
            "/admin/data-transfer/export-orders",
            AdminDataTransferController::export_orders,
        )
        .post(
            "/admin/data-transfer/products/import",
            AdminDataTransferController::import_products,
        )
        // rma + gdpr (admin)
        .get("/admin/rma", RmaGdprController::admin_rmas)
        .post(
            "/admin/rma/status/{id}",
            RmaGdprController::admin_update_status,
        )
        .get("/admin/gdpr", RmaGdprController::admin_gdpr_requests)
        .post(
            "/admin/gdpr/status/{id}",
            RmaGdprController::admin_update_gdpr_status,
        )
        // cms
        .get("/cms/page/{url_key}", AdminCmsController::show_page)
        .post("/admin/cms/pages", AdminCmsController::pages_grid)
        .post("/admin/cms/pages/store", AdminCmsController::store)
        .get("/admin/cms/pages/view/{id}", AdminCmsController::view)
        .put("/admin/cms/pages/edit/{id}", AdminCmsController::update)
        .delete("/admin/cms/pages/{id}", AdminCmsController::destroy)
        // seo
        .get("/seo/sitemap.xml", AdminSeoController::sitemap)
        .post(
            "/admin/seo/url-rewrites",
            AdminSeoController::url_rewrites_grid,
        )
        .post(
            "/admin/seo/url-rewrites/store",
            AdminSeoController::store_url_rewrite,
        )
        .put(
            "/admin/seo/url-rewrites/edit/{id}",
            AdminSeoController::update_url_rewrite,
        )
        .delete(
            "/admin/seo/url-rewrites/{id}",
            AdminSeoController::destroy_url_rewrite,
        )
        .post(
            "/admin/seo/search-terms",
            AdminSeoController::search_terms_grid,
        )
        .put(
            "/admin/seo/search-terms/edit/{id}",
            AdminSeoController::update_search_term,
        )
        .delete(
            "/admin/seo/search-terms/{id}",
            AdminSeoController::destroy_search_term,
        )
        .post(
            "/admin/seo/search-synonyms",
            AdminSeoController::search_synonyms_grid,
        )
        .post(
            "/admin/seo/search-synonyms/store",
            AdminSeoController::store_search_synonym,
        )
        .put(
            "/admin/seo/search-synonyms/edit/{id}",
            AdminSeoController::update_search_synonym,
        )
        .delete(
            "/admin/seo/search-synonyms/{id}",
            AdminSeoController::destroy_search_synonym,
        )
        // customers
        .post("/admin/customers", AdminCustomerController::grid)
        .post("/admin/customers/store", AdminCustomerController::store)
        .get("/admin/customers/view/{id}", AdminCustomerController::view)
        .put(
            "/admin/customers/edit/{id}",
            AdminCustomerController::update,
        )
        .delete("/admin/customers/{id}", AdminCustomerController::destroy)
        .get("/admin/customers/groups", AdminCustomerController::groups)
        .post(
            "/admin/customers/groups/store",
            AdminCustomerController::store_group,
        )
        .put(
            "/admin/customers/groups/edit/{id}",
            AdminCustomerController::update_group,
        )
        .delete(
            "/admin/customers/groups/{id}",
            AdminCustomerController::destroy_group,
        )
        .post("/admin/customers/reviews", AdminCustomerController::reviews)
        .put(
            "/admin/customers/reviews/{id}/status",
            AdminCustomerController::review_status,
        )
        .get(
            "/admin/seo/subscribers",
            AdminCustomerController::subscribers,
        )
        .put(
            "/admin/seo/subscribers/{id}",
            AdminCustomerController::update_subscriber,
        )
        // sales
        .post("/admin/sales/orders", AdminSalesController::orders_grid)
        .get(
            "/admin/sales/orders/view/{id}",
            AdminSalesController::order_view,
        )
        .post(
            "/admin/sales/orders/{id}/cancel",
            AdminSalesController::order_cancel,
        )
        .post(
            "/admin/sales/orders/{id}/capture",
            AdminSalesController::order_capture,
        )
        .post(
            "/admin/sales/orders/comment/{order_id}",
            AdminSalesController::order_comment,
        )
        .get(
            "/admin/sales/orders/search",
            AdminSalesController::order_search,
        )
        .post(
            "/admin/sales/invoices/create/{order_id}",
            AdminSalesController::invoice_create,
        )
        .get(
            "/admin/sales/invoices/view/{id}",
            AdminSalesController::invoice_view,
        )
        .get(
            "/admin/sales/invoices/print/{id}",
            AdminSalesController::invoice_print,
        )
        .post("/admin/sales/invoices", AdminSalesController::invoices_grid)
        .post(
            "/admin/sales/shipments",
            AdminSalesController::shipments_grid,
        )
        .post("/admin/sales/refunds", AdminSalesController::refunds_grid)
        .post(
            "/admin/sales/shipments/create/{order_id}",
            AdminSalesController::shipment_create,
        )
        .get(
            "/admin/sales/shipments/view/{id}",
            AdminSalesController::shipment_view,
        )
        .post(
            "/admin/sales/refunds/create/{order_id}",
            AdminSalesController::refund_create,
        )
        .get(
            "/admin/sales/refunds/view/{id}",
            AdminSalesController::refund_view,
        )
        // settings
        .get("/admin/settings/users", AdminSettingController::users)
        .post("/admin/settings/users", AdminSettingController::store_user)
        .put(
            "/admin/settings/users/{id}",
            AdminSettingController::update_user,
        )
        .delete(
            "/admin/settings/users/{id}",
            AdminSettingController::destroy_user,
        )
        .get("/admin/settings/roles", AdminSettingController::roles)
        .post("/admin/settings/roles", AdminSettingController::store_role)
        .put(
            "/admin/settings/roles/{id}",
            AdminSettingController::update_role,
        )
        .delete(
            "/admin/settings/roles/{id}",
            AdminSettingController::destroy_role,
        )
        .get("/admin/settings/locales", AdminSettingController::locales)
        .post(
            "/admin/settings/locales",
            AdminSettingController::store_locale,
        )
        .put(
            "/admin/settings/locales/edit/{id}",
            AdminSettingController::update_locale,
        )
        .delete(
            "/admin/settings/locales/{id}",
            AdminSettingController::destroy_locale,
        )
        .get(
            "/admin/settings/currencies",
            AdminSettingController::currencies,
        )
        .post(
            "/admin/settings/currencies",
            AdminSettingController::store_currency,
        )
        .put(
            "/admin/settings/currencies/edit/{id}",
            AdminSettingController::update_currency,
        )
        .delete(
            "/admin/settings/currencies/{id}",
            AdminSettingController::destroy_currency,
        )
        .get("/admin/settings/channels", AdminSettingController::channels)
        .post(
            "/admin/settings/channels",
            AdminSettingController::store_channel,
        )
        .put(
            "/admin/settings/channels/edit/{id}",
            AdminSettingController::update_channel,
        )
        .delete(
            "/admin/settings/channels/{id}",
            AdminSettingController::destroy_channel,
        )
        .get(
            "/admin/settings/taxes/categories",
            AdminSettingController::tax_categories,
        )
        .post(
            "/admin/settings/taxes/categories",
            AdminSettingController::store_tax_category,
        )
        .put(
            "/admin/settings/taxes/categories/edit/{id}",
            AdminSettingController::update_tax_category,
        )
        .delete(
            "/admin/settings/taxes/categories/{id}",
            AdminSettingController::destroy_tax_category,
        )
        .get(
            "/admin/settings/taxes/rates",
            AdminSettingController::tax_rates,
        )
        .post(
            "/admin/settings/taxes/rates",
            AdminSettingController::store_tax_rate,
        )
        .put(
            "/admin/settings/taxes/rates/edit/{id}",
            AdminSettingController::update_tax_rate,
        )
        .delete(
            "/admin/settings/taxes/rates/{id}",
            AdminSettingController::destroy_tax_rate,
        )
        .get(
            "/admin/settings/exchange-rates",
            AdminSettingController::exchange_rates,
        )
        .post(
            "/admin/settings/exchange-rates",
            AdminSettingController::store_exchange_rate,
        )
        .put(
            "/admin/settings/exchange-rates/edit/{id}",
            AdminSettingController::update_exchange_rate,
        )
        .delete(
            "/admin/settings/exchange-rates/{id}",
            AdminSettingController::destroy_exchange_rate,
        )
        .get(
            "/admin/configuration/{code}",
            AdminSettingController::configuration,
        )
        .post(
            "/admin/configuration",
            AdminSettingController::save_configuration,
        )
        .get("/admin/settings/ai", AdminSettingController::ai_settings)
        .post(
            "/admin/settings/ai",
            AdminSettingController::save_ai_settings,
        )
        .post(
            "/admin/settings/ai/test",
            AdminSettingController::test_ai_connection,
        )
        .get(
            "/admin/settings/ai/status",
            AdminSettingController::ai_status,
        )
        .get("/admin/agent/chats", AgentController::chats)
        .post("/admin/agent/chats", AgentController::create_chat)
        .get("/admin/agent/chats/{id}", AgentController::chat_messages)
        .delete("/admin/agent/chats/{id}", AgentController::delete_chat)
        .get(
            "/admin/agent/chats/{id}/attachments/{file}",
            AgentController::attachment,
        )
        .post(
            "/admin/agent/chats/{id}/messages",
            AgentController::send_message,
        )
        .get(
            "/admin/settings/inventory-sources",
            AdminSettingController::inventory_sources,
        )
        .post(
            "/admin/settings/inventory-sources/store",
            AdminSettingController::store_inventory_source,
        )
        .put(
            "/admin/settings/inventory-sources/edit/{id}",
            AdminSettingController::update_inventory_source,
        )
        .delete(
            "/admin/settings/inventory-sources/{id}",
            AdminSettingController::destroy_inventory_source,
        )
        .get(
            "/admin/appearance/theme-sections/{locale}",
            AdminSettingController::theme_sections,
        )
        .get(
            "/admin/appearance/sections/list/{locale}",
            AdminAppearanceController::sections,
        )
        .post(
            "/admin/appearance/sections/store",
            AdminAppearanceController::store,
        )
        .put(
            "/admin/appearance/sections/edit/{id}",
            AdminAppearanceController::update,
        )
        .delete(
            "/admin/appearance/sections/{id}",
            AdminAppearanceController::destroy,
        )
        .post(
            "/admin/appearance/sections/reorder",
            AdminAppearanceController::reorder,
        )
        .post(
            "/admin/appearance/sections/status/{id}",
            AdminAppearanceController::toggle_status,
        )
        // marketing communications
        .get(
            "/admin/marketing/communications/templates",
            AdminCommunicationController::templates,
        )
        .post(
            "/admin/marketing/communications/templates/store",
            AdminCommunicationController::store_template,
        )
        .put(
            "/admin/marketing/communications/templates/edit/{id}",
            AdminCommunicationController::update_template,
        )
        .delete(
            "/admin/marketing/communications/templates/{id}",
            AdminCommunicationController::destroy_template,
        )
        .get(
            "/admin/marketing/communications/events",
            AdminCommunicationController::events,
        )
        .post(
            "/admin/marketing/communications/events/store",
            AdminCommunicationController::store_event,
        )
        .put(
            "/admin/marketing/communications/events/edit/{id}",
            AdminCommunicationController::update_event,
        )
        .delete(
            "/admin/marketing/communications/events/{id}",
            AdminCommunicationController::destroy_event,
        )
        .get(
            "/admin/marketing/communications/campaigns",
            AdminCommunicationController::campaigns,
        )
        .post(
            "/admin/marketing/communications/campaigns/store",
            AdminCommunicationController::store_campaign,
        )
        .put(
            "/admin/marketing/communications/campaigns/edit/{id}",
            AdminCommunicationController::update_campaign,
        )
        .delete(
            "/admin/marketing/communications/campaigns/{id}",
            AdminCommunicationController::destroy_campaign,
        )
        .post(
            "/admin/marketing/communications/campaigns/send/{id}",
            AdminCommunicationController::send_campaign,
        )
}
