use utoipa::openapi::security::{ApiKey, ApiKeyValue, Http, HttpAuthScheme, SecurityScheme};
use utoipa::Modify;
use utoipa::OpenApi;

use crate::handlers::{
    api_error, apikey_handlers, attendance_handlers, auth_handlers, cart_handlers, cash_handlers,
    category_handlers, change_password_handlers, checkout_handlers, complaint_handlers,
    customer_handlers, dashboard_handlers, database_backup_handlers, debt_handlers,
    discount_handlers, email_handlers, email_verification_handlers, employee_handlers,
    feature_handlers, landing_handlers, loyalty_handlers, membership_tier_handlers,
    notification_handlers, order_handlers, owner_report_handlers, password_reset_handlers,
    payment_method_handlers, platform_qris_handlers, product_handlers, recognition_handlers,
    register_handlers, report_handlers, return_handlers, spoofing_handlers, stock_handlers,
    stock_transfer_handlers, store_expense_handlers, store_handlers, store_product_handlers,
    store_qris_handlers, store_setting_handlers, subscription_handlers, super_admin_handlers,
    supplier_handlers, user_handlers, whatsapp_handlers, whatsapp_messaging_handlers,
    whatsapp_order_handlers,
};

use crate::dtos::{
    dto_api_key, dto_attendance, dto_auth, dto_cart, dto_cash, dto_category, dto_change_password,
    dto_checkout, dto_complaint, dto_customer, dto_dashboard, dto_database_backup, dto_debt,
    dto_discount, dto_email, dto_email_verification, dto_employee, dto_feature,
    dto_forgot_password, dto_landing, dto_loyalty, dto_membership_tier, dto_notification,
    dto_order, dto_owner_report, dto_payment_method, dto_platform_qris, dto_product,
    dto_recognition, dto_register, dto_report, dto_return, dto_stock, dto_stock_transfer,
    dto_store, dto_store_expense, dto_store_product, dto_store_qris, dto_store_setting,
    dto_subscription, dto_super_admin, dto_supplier, dto_user, dto_whatsapp,
    dto_whatsapp_messaging, dto_whatsapp_order,
};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Trixora POS API (Axum-Rust + SeaORM + OpenAPI)",
        version = "1.0.0",
        description = "Trixora POS API built using Axum and SeaORM. \
            It provides endpoints for HR management, employee management, \
            store management, shift management, and scheduling system."
    ),
    servers(
        (url = "http://localhost:3030", description = "Local server"),
        (url = "https://api-app.trixora.id", description = "Production server")
    ),
    paths(
        // REGISTER
        register_handlers::register,

        // AUTH
        auth_handlers::login_auth,
        auth_handlers::verify_login_otp,
        auth_handlers::resend_login_otp,
        auth_handlers::refresh_token,
        auth_handlers::logout_auth,

        // FORGOT / RESET PASSWORD
        password_reset_handlers::forgot_password,
        password_reset_handlers::reset_password,

        // EMAIL VERIFICATION
        email_verification_handlers::verify_email,
        email_verification_handlers::resend_verification,

        // CHANGE PASSWORD
        change_password_handlers::change_password,

        // USER
        user_handlers::create_user,
        user_handlers::get_all_users,
        user_handlers::update_user,
        user_handlers::delete_user,

        // API KEY
        apikey_handlers::create_apikey,
        apikey_handlers::get_all_apikeys,
        apikey_handlers::update_apikey,
        apikey_handlers::delete_apikey,

        // ATTENDANCE (PRESENSI)
        attendance_handlers::get_all_attendances,
        attendance_handlers::create_attendance,
        attendance_handlers::update_attendance,
        attendance_handlers::delete_attendance,
        attendance_handlers::check_in,
        attendance_handlers::check_out,

        // STORE
        store_handlers::create_store,        store_handlers::get_all_stores,
        store_handlers::update_store,
        store_handlers::delete_store,

        // STORE SETTING (PAJAK & STRUK)
        store_setting_handlers::get_store_setting,
        store_setting_handlers::update_store_setting,

        // STORE QRIS (QRIS DINAMIS)
        store_qris_handlers::get_store_qris,
        store_qris_handlers::get_store_qris_qr,
        store_qris_handlers::upload_store_qris,
        store_qris_handlers::update_store_qris,
        store_qris_handlers::delete_store_qris,

        // RECOGNITION
        recognition_handlers::enroll,
        recognition_handlers::verify,

        // FACE SPOOFING
        spoofing_handlers::face_anti_spoofing,

        // EMAIL
        email_handlers::send_email_handler,

        // CATEGORY
        category_handlers::create_category,
        category_handlers::get_all_categories,
        category_handlers::get_category_by_id,
        category_handlers::update_category,
        category_handlers::delete_category,

        // DEBT (HUTANG PELANGGAN & CICILAN)
        debt_handlers::create_debt,
        debt_handlers::get_all_debts,
        debt_handlers::get_debt_summary,
        debt_handlers::get_debt_by_id,
        debt_handlers::update_debt,
        debt_handlers::delete_debt,
        debt_handlers::record_debt_payment,
        debt_handlers::list_debt_payments,

        // PAYMENT METHOD
        payment_method_handlers::get_all_payment_methods,
        payment_method_handlers::update_payment_method,

        // DISCOUNT (PER TOKO)
        discount_handlers::get_all_discounts,
        discount_handlers::get_discount,
        discount_handlers::create_discount,
        discount_handlers::update_discount,
        discount_handlers::update_discount_active,
        discount_handlers::delete_discount,

        // WHATSAPP (PER TOKO)
        whatsapp_handlers::list_sessions,
        whatsapp_handlers::get_session,
        whatsapp_handlers::create_session,
        whatsapp_handlers::update_session,
        whatsapp_handlers::delete_session,
        whatsapp_handlers::connect_session,
        whatsapp_handlers::disconnect_session,
        whatsapp_handlers::logout_session,
        whatsapp_handlers::restart_session,
        whatsapp_handlers::session_status,
        whatsapp_handlers::send_receipt,
        whatsapp_handlers::send_message,
        whatsapp_handlers::list_logs,
        whatsapp_handlers::get_settings,
        whatsapp_handlers::update_settings,
        crate::services::whatsapp::ws::session_ws,

        // WHATSAPP MESSAGING (TEMPLATE / BROADCAST / CAMPAIGN / REMINDER)
        whatsapp_messaging_handlers::list_templates,
        whatsapp_messaging_handlers::create_template,
        whatsapp_messaging_handlers::get_template,
        whatsapp_messaging_handlers::update_template,
        whatsapp_messaging_handlers::delete_template,
        whatsapp_messaging_handlers::list_broadcasts,
        whatsapp_messaging_handlers::create_broadcast,
        whatsapp_messaging_handlers::get_broadcast,
        whatsapp_messaging_handlers::delete_broadcast,
        whatsapp_messaging_handlers::send_broadcast,
        whatsapp_messaging_handlers::cancel_broadcast,
        whatsapp_messaging_handlers::list_broadcast_recipients,
        whatsapp_messaging_handlers::list_campaigns,
        whatsapp_messaging_handlers::create_campaign,
        whatsapp_messaging_handlers::get_campaign,
        whatsapp_messaging_handlers::delete_campaign,
        whatsapp_messaging_handlers::send_campaign,
        whatsapp_messaging_handlers::cancel_campaign,
        whatsapp_messaging_handlers::list_campaign_recipients,
        whatsapp_messaging_handlers::list_reminders,
        whatsapp_messaging_handlers::create_reminder,
        whatsapp_messaging_handlers::get_reminder,
        whatsapp_messaging_handlers::update_reminder,
        whatsapp_messaging_handlers::delete_reminder,
        whatsapp_messaging_handlers::send_reminder,
        whatsapp_messaging_handlers::cancel_reminder,

        // WHATSAPP ORDERS (ORDER DARI CHAT MASUK)
        whatsapp_order_handlers::list_orders,
        whatsapp_order_handlers::confirm_order,
        whatsapp_order_handlers::cancel_order,

        // STORE EXPENSE (PER TOKO)
        store_expense_handlers::get_all_store_expenses,
        store_expense_handlers::get_store_expense_summary,
        store_expense_handlers::get_store_expense,
        store_expense_handlers::create_store_expense,
        store_expense_handlers::update_store_expense,
        store_expense_handlers::delete_store_expense,

        // MEMBERSHIP TIER (PER TOKO)
        membership_tier_handlers::get_all_membership_tiers,
        membership_tier_handlers::get_membership_tier,
        membership_tier_handlers::create_membership_tier,
        membership_tier_handlers::update_membership_tier,
        membership_tier_handlers::update_membership_tier_active,
        membership_tier_handlers::delete_membership_tier,

        // CUSTOMER
        customer_handlers::create_customer,
        customer_handlers::get_all_customers,
        customer_handlers::get_customer_by_id,
        customer_handlers::update_customer,
        customer_handlers::delete_customer,

        // SUPPLIER
        supplier_handlers::create_supplier,
        supplier_handlers::get_all_suppliers,
        supplier_handlers::get_supplier_summary,
        supplier_handlers::get_supplier_by_id,
        supplier_handlers::update_supplier,
        supplier_handlers::delete_supplier,

        // LOYALTY & MEMBERSHIP
        loyalty_handlers::get_loyalty_settings,
        loyalty_handlers::update_loyalty_settings,
        loyalty_handlers::get_members,
        loyalty_handlers::get_member_summary,
        loyalty_handlers::get_member,
        loyalty_handlers::create_member,
        loyalty_handlers::update_member,
        loyalty_handlers::delete_member,
        loyalty_handlers::adjust_member_points,
        loyalty_handlers::get_point_history,
        loyalty_handlers::get_member_checkout_info,
        loyalty_handlers::get_loyalty_audit_logs,
        // PRODUCT
        product_handlers::create_product,
        product_handlers::get_all_products,
        product_handlers::get_product_by_id,
        product_handlers::update_product,
        product_handlers::delete_product,

        // EMPLOYEE
        employee_handlers::create_employee,
        employee_handlers::get_all_employees,
        employee_handlers::get_employee_by_id,
        employee_handlers::update_employee,
        employee_handlers::delete_employee,
        employee_handlers::update_store_employee,

        // CART
        cart_handlers::create_cart,
        cart_handlers::get_all_carts,
        cart_handlers::get_cart_by_id,
        cart_handlers::delete_cart,
        cart_handlers::add_cart_item,
        cart_handlers::update_cart_item_qty,
        cart_handlers::remove_cart_item,
        cart_handlers::clear_cart,

        // CASH MANAGEMENT (PER STORE)
        cash_handlers::get_cash_registers,
        cash_handlers::open_cash_session,
        cash_handlers::get_cash_sessions,
        cash_handlers::get_active_cash_session,
        cash_handlers::get_cash_session,
        cash_handlers::close_cash_session,
        cash_handlers::get_cash_session_report,
        cash_handlers::create_cash_transaction,
        cash_handlers::get_cash_transactions,
        cash_handlers::get_cash_report,

        // CHECKOUT
        checkout_handlers::checkout,

        // STOCK
        stock_handlers::get_all_stocks,
        stock_handlers::add_stock,
        stock_handlers::reduce_stock,
        stock_handlers::adjust_stock,
        stock_handlers::update_min_stock,
        stock_handlers::get_movements,

        // STOCK TRANSFER
        stock_transfer_handlers::create_stock_transfer,
        stock_transfer_handlers::get_all_stock_transfers,
        stock_transfer_handlers::get_stock_transfer,
        stock_transfer_handlers::send_stock_transfer,
        stock_transfer_handlers::receive_stock_transfer,
        stock_transfer_handlers::cancel_stock_transfer,

        // RETURN & REFUND
        return_handlers::lookup_invoice,
        return_handlers::create_return,
        return_handlers::get_all_returns,
        return_handlers::get_return,
        return_handlers::approve_return,
        return_handlers::reject_return,
        return_handlers::get_audit_logs,

        // STORE PRODUCT (POS)
        store_product_handlers::get_all_store_products,
        store_product_handlers::assign_store_product,
        store_product_handlers::bulk_assign_store_products,
        store_product_handlers::update_store_product,
        store_product_handlers::unassign_store_product,

        // ORDER
        order_handlers::get_all_orders,
        // DASHBOARD
        dashboard_handlers::get_summary,
        dashboard_handlers::get_store_performance,
        dashboard_handlers::get_sales_trend,

        // REPORT
        report_handlers::get_report,
        report_handlers::get_transactions,

        // OWNER REPORT (konsolidasi seluruh toko)
        owner_report_handlers::get_owner_report,
        owner_report_handlers::get_inventory_valuation,

        // PUBLIC LANDING
        landing_handlers::get_plans,
        landing_handlers::get_stores,

        // SUBSCRIBE
        subscription_handlers::get_plans,
        subscription_handlers::get_overview,
        subscription_handlers::subscribe,

        // SUBSCRIBE — ADMIN (SUPER_ADMIN)
        subscription_handlers::get_admin_plans,
        subscription_handlers::create_admin_plan,
        subscription_handlers::update_admin_plan,
        subscription_handlers::delete_admin_plan,
        subscription_handlers::confirm_subscription,

        // SUBSCRIBE — QRIS DINAMIS (modal pembayaran)
        subscription_handlers::get_subscribe_qris,
        platform_qris_handlers::get_platform_qris,
        platform_qris_handlers::upload_platform_qris,
        platform_qris_handlers::update_platform_qris,
        platform_qris_handlers::delete_platform_qris,

        // FEATURE (aktivasi fitur dinamis berbasis langganan)
        feature_handlers::get_features,
        feature_handlers::create_feature,
        feature_handlers::update_feature,
        feature_handlers::delete_feature,
        feature_handlers::get_plan_features,
        feature_handlers::update_plan_features,
        feature_handlers::get_active_features,

        // SUPER ADMIN (data platform)
        super_admin_handlers::get_summary,
        super_admin_handlers::get_registrants,
        super_admin_handlers::get_registered_stores,
        super_admin_handlers::get_subscribers,
        super_admin_handlers::get_transaction_overview,
        super_admin_handlers::get_system_monitoring,

        // DATABASE BACKUP (SUPER_ADMIN)
        database_backup_handlers::create_backup,
        database_backup_handlers::list_backups,
        database_backup_handlers::download_backup,
        database_backup_handlers::delete_backup,

        // COMPLAINT (tiket pengaduan)
        complaint_handlers::get_my_complaints,
        complaint_handlers::create_complaint,
        complaint_handlers::get_all_complaints,
        complaint_handlers::update_complaint,

        // NOTIFICATION CENTER (semua user; manajemen khusus SUPER_ADMIN)
        notification_handlers::get_notifications,
        notification_handlers::get_unread_count,
        notification_handlers::mark_notification_read,
        notification_handlers::mark_all_notifications_read,
        notification_handlers::broadcast_notification,
    ),
    components(schemas(
        // REGISTER
        dto_register::RegisterDto,
        dto_register::RegisterResponse,
        dto_register::RegisterData,
        dto_register::RegisterUser,
        dto_register::RegisterStore,
        dto_register::LoginDto,
        dto_register::AuthResponse,

        // AUTH
        dto_auth::RequestDtoLogin,
        dto_auth::RequestDtoVerifyOtp,
        dto_auth::RequestDtoResendOtp,
        dto_auth::RequestDtoRefreshToken,
        dto_auth::LoginResponse,
        dto_auth::OtpChallengeResponse,
        dto_auth::User,

        // FORGOT / RESET PASSWORD
        dto_forgot_password::ForgotPasswordDto,
        dto_forgot_password::ResetPasswordDto,
        dto_forgot_password::ResponseOutput,

        // EMAIL VERIFICATION
        dto_email_verification::VerifyEmailDto,
        dto_email_verification::ResendVerificationDto,
        dto_email_verification::EmailVerificationResponse,

        // CHANGE PASSWORD
        dto_change_password::ChangePasswordDto,
        dto_change_password::ResponseOutput,

        // USER
        dto_user::CreateUserDto,
        dto_user::UpdateUserDto,
        dto_user::User,
        dto_user::ResponseOutput,
        dto_user::ResponseUpdateOutput,
        dto_user::PaginatedOutput,
        dto_user::PaginationMeta,

        // API KEY
        dto_api_key::CreateApiKeyDto,
        dto_api_key::UpdateApiKeyDto,
        dto_api_key::ManageApiKey,
        dto_api_key::ResponseOutput,
        dto_api_key::ResponseUpdateOutput,
        dto_api_key::PaginatedOutput,
        dto_api_key::PaginationMeta,

        // STORE
        dto_store::CreateStoreDto,
        dto_store::UpdateStoreDto,
        dto_store::Store,
        dto_store::ResponseOutput,
        dto_store::ResponseUpdateOutput,
        dto_store::PaginatedOutput,
        dto_store::PaginationMeta,
        dto_store::QueryParams,

        // STORE SETTING (PAJAK & STRUK)
        dto_store_setting::StoreSetting,
        dto_store_setting::UpdateStoreSettingDto,
        dto_store_setting::QueryParams,
        dto_store_setting::ResponseOutput,

        // STORE QRIS (QRIS DINAMIS)
        dto_store_qris::StoreQris,
        dto_store_qris::UpdateStoreQrisDto,
        dto_store_qris::QueryParams,
        dto_store_qris::ResponseOutput,
        dto_store_qris::StoreQrisQr,
        dto_store_qris::QrQueryParams,
        dto_store_qris::QrResponseOutput,
        dto_store_qris::MessageOutput,
        // RECOGNITION
        dto_recognition::FaceEnrollDto,
        dto_recognition::FaceVerifyDto,
        dto_recognition::EnrollRes,
        dto_recognition::VerifyRes,

        // EMAIL
        dto_email::RequestEmailDto,

        // CATEGORY
        dto_category::CreateCategoryDto,
        dto_category::UpdateCategoryDto,
        dto_category::Category,
        dto_category::ResponseOutput,
        dto_category::ResponseUpdateOutput,
        dto_category::PaginatedOutput,
        dto_category::PaginationMeta,
        dto_category::QueryParams,

        // PAYMENT METHOD
        dto_payment_method::PaymentMethod,
        dto_payment_method::UpdatePaymentMethodDto,
        dto_payment_method::ResponseUpdateOutput,
        dto_payment_method::PaginatedOutput,
        dto_payment_method::PaginationMeta,
        dto_payment_method::QueryParams,

        // DEBT (HUTANG PELANGGAN & CICILAN)
        dto_debt::Debt,
        dto_debt::DebtPayment,
        dto_debt::DebtDetail,
        dto_debt::DebtSummary,
        dto_debt::CreateDebtDto,
        dto_debt::UpdateDebtDto,
        dto_debt::CreateDebtPaymentDto,
        dto_debt::QueryParams,
        dto_debt::PaymentQueryParams,
        dto_debt::SummaryQueryParams,
        dto_debt::ResponseOutput,
        dto_debt::ResponseUpdateOutput,
        dto_debt::ResponseDetailOutput,
        dto_debt::ResponsePaymentOutput,
        dto_debt::ResponseSummaryOutput,
        dto_debt::PaginatedOutput,
        dto_debt::PaginatedPaymentOutput,
        dto_debt::PaginationMeta,

        // DISCOUNT (PER TOKO)
        dto_discount::Discount,
        dto_discount::DiscountGroupDto,
        dto_discount::DiscountGroupItemDto,
        dto_discount::CreateDiscountDto,
        dto_discount::UpdateDiscountDto,
        dto_discount::UpdateDiscountActiveDto,
        dto_discount::QueryParams,
        dto_discount::ResponseOutput,
        dto_discount::ResponseUpdateOutput,
        dto_discount::PaginatedOutput,

        // WHATSAPP (PER TOKO)
        dto_whatsapp::WhatsAppSession,
        dto_whatsapp::CreateWhatsAppSessionDto,
        dto_whatsapp::UpdateWhatsAppSessionDto,
        dto_whatsapp::SessionQueryParams,
        dto_whatsapp::PaginatedSessionOutput,
        dto_whatsapp::SessionResponse,
        dto_whatsapp::ResponseOutput,
        dto_whatsapp::ConnectResult,
        dto_whatsapp::SessionStatusOutput,
        dto_whatsapp::SendReceiptDto,
        dto_whatsapp::SendMessageDto,
        dto_whatsapp::MessageLog,
        dto_whatsapp::MessageLogQueryParams,
        dto_whatsapp::PaginatedMessageLogOutput,
        dto_whatsapp::SendResultOutput,
        dto_whatsapp::WhatsAppStoreSetting,
        dto_whatsapp::UpdateWhatsAppSettingDto,
        dto_whatsapp::SettingResponse,

        // WHATSAPP MESSAGING
        dto_whatsapp_messaging::MessagingResponseOutput,
        dto_whatsapp_messaging::QueuedOutput,
        dto_whatsapp_messaging::TemplateData,
        dto_whatsapp_messaging::CreateTemplateDto,
        dto_whatsapp_messaging::UpdateTemplateDto,
        dto_whatsapp_messaging::TemplateQueryParams,
        dto_whatsapp_messaging::TemplateListOutput,
        dto_whatsapp_messaging::TemplateResponse,
        dto_whatsapp_messaging::MessagingQueryParams,
        dto_whatsapp_messaging::RecipientQueryParams,
        dto_whatsapp_messaging::BroadcastData,
        dto_whatsapp_messaging::CreateBroadcastDto,
        dto_whatsapp_messaging::BroadcastListOutput,
        dto_whatsapp_messaging::BroadcastResponse,
        dto_whatsapp_messaging::BroadcastRecipientData,
        dto_whatsapp_messaging::BroadcastRecipientListOutput,
        dto_whatsapp_messaging::CampaignData,
        dto_whatsapp_messaging::CreateCampaignDto,
        dto_whatsapp_messaging::CampaignListOutput,
        dto_whatsapp_messaging::CampaignResponse,
        dto_whatsapp_messaging::CampaignRecipientData,
        dto_whatsapp_messaging::CampaignRecipientListOutput,
        dto_whatsapp_messaging::ReminderData,
        dto_whatsapp_messaging::CreateReminderDto,
        dto_whatsapp_messaging::UpdateReminderDto,
        dto_whatsapp_messaging::ReminderListOutput,
        dto_whatsapp_messaging::ReminderResponse,

        // WHATSAPP ORDERS
        dto_whatsapp_order::WhatsAppOrderItemData,
        dto_whatsapp_order::WhatsAppOrderData,
        dto_whatsapp_order::WhatsAppOrderQueryParams,
        dto_whatsapp_order::WhatsAppOrderListOutput,
        dto_whatsapp_order::WhatsAppOrderResponse,
        dto_whatsapp_order::WhatsAppOrderMessageOutput,

        // STORE EXPENSE
        dto_store_expense::StoreExpense,
        dto_store_expense::CreateStoreExpenseDto,
        dto_store_expense::UpdateStoreExpenseDto,
        dto_store_expense::QueryParams,
        dto_store_expense::SummaryQueryParams,
        dto_store_expense::ExpenseCategorySummary,
        dto_store_expense::ExpenseSummary,
        dto_store_expense::SummaryOutput,
        dto_store_expense::ResponseOutput,
        dto_store_expense::ResponseUpdateOutput,
        dto_store_expense::PaginatedOutput,

        // MEMBERSHIP TIER
        dto_membership_tier::MembershipTier,
        dto_membership_tier::CreateMembershipTierDto,
        dto_membership_tier::UpdateMembershipTierDto,
        dto_membership_tier::UpdateMembershipTierActiveDto,
        dto_membership_tier::QueryParams,
        dto_membership_tier::ResponseOutput,
        dto_membership_tier::ResponseUpdateOutput,
        dto_membership_tier::PaginatedOutput,

        // CUSTOMER
        dto_customer::CreateCustomerDto,
        dto_customer::UpdateCustomerDto,
        dto_customer::Customer,
        dto_customer::ResponseOutput,
        dto_customer::ResponseUpdateOutput,
        dto_customer::PaginatedOutput,
        dto_customer::PaginationMeta,
        dto_customer::QueryParams,

        // PRODUCT
        dto_product::CreateProductDto,
        dto_product::UpdateProductDto,
        dto_product::Product,
        dto_product::ResponseOutput,
        dto_product::ResponseUpdateOutput,
        dto_product::PaginatedOutput,
        dto_product::PaginationMeta,
        dto_product::QueryParams,

        // SUPPLIER
        dto_supplier::CreateSupplierDto,
        dto_supplier::UpdateSupplierDto,
        dto_supplier::Supplier,
        dto_supplier::ResponseOutput,
        dto_supplier::ResponseSupplierOutput,
        dto_supplier::PaginatedOutput,
        dto_supplier::PaginationMeta,
        dto_supplier::SupplierSummary,
        dto_supplier::SupplierSummaryOutput,
        dto_supplier::QueryParams,

        // LOYALTY & MEMBERSHIP
        dto_loyalty::LoyaltySettings,
        dto_loyalty::UpdateLoyaltySettingsDto,
        dto_loyalty::LoyaltySettingsOutput,
        dto_loyalty::CreateMemberDto,
        dto_loyalty::UpdateMemberDto,
        dto_loyalty::Member,
        dto_loyalty::MemberOutput,
        dto_loyalty::MemberQueryParams,
        dto_loyalty::PaginatedMemberOutput,
        dto_loyalty::PaginationMeta,
        dto_loyalty::MemberSummary,
        dto_loyalty::MemberSummaryOutput,
        dto_loyalty::MemberCheckoutInfo,
        dto_loyalty::MemberCheckoutInfoOutput,
        dto_loyalty::MemberCheckoutQuery,
        dto_loyalty::PointHistoryItem,
        dto_loyalty::PointHistoryQueryParams,
        dto_loyalty::PaginatedPointHistoryOutput,
        dto_loyalty::AdjustPointDto,
        dto_loyalty::CheckoutPoints,
        dto_loyalty::LoyaltyAuditLog,
        dto_loyalty::PaginatedLoyaltyAuditOutput,
        dto_loyalty::ResponseOutput,
        // ATTENDANCE (PRESENSI)
        dto_attendance::CreateAttendanceDto,
        dto_attendance::UpdateAttendanceDto,
        dto_attendance::AttendanceStoreDto,
        dto_attendance::Attendance,
        dto_attendance::ResponseOutput,
        dto_attendance::ResponseUpdateOutput,
        dto_attendance::PaginatedOutput,
        dto_attendance::QueryParams,

        // EMPLOYEE
        dto_employee::CreateEmployeeDto,        dto_employee::UpdateEmployeeDto,
        dto_employee::UpdateStoreEmployeeDto,
        dto_employee::Employee,
        dto_employee::ResponseOutput,
        dto_employee::ResponseUpdateOutput,
        dto_employee::PaginatedOutput,
        dto_employee::PaginationMeta,
        dto_employee::QueryParams,

        // CART
        dto_cart::CreateCartDto,
        dto_cart::AddCartItemDto,
        dto_cart::UpdateCartItemQtyDto,
        dto_cart::Cart,
        dto_cart::CartItem,
        dto_cart::CartWithItems,
        dto_cart::CartResponse,
        dto_cart::CartDetailResponse,
        dto_cart::CartListResponse,
        dto_cart::CartItemResponse,
        dto_cart::PaginationMeta,

        // CASH MANAGEMENT (PER STORE)
        dto_cash::OpenCashSessionDto,
        dto_cash::CloseCashSessionDto,
        dto_cash::CreateCashTransactionDto,
        dto_cash::CashRegister,
        dto_cash::RegisterListOutput,
        dto_cash::CashSession,
        dto_cash::CashTransaction,
        dto_cash::CashSessionReport,
        dto_cash::CashReportTotals,
        dto_cash::StoreCashReportRow,
        dto_cash::StoreCashReport,
        dto_cash::SessionQueryParams,
        dto_cash::TransactionQueryParams,
        dto_cash::ActiveSessionQuery,
        dto_cash::ReportQueryParams,
        dto_cash::ResponseOutput,
        dto_cash::SessionOutput,
        dto_cash::ActiveSessionOutput,
        dto_cash::TransactionOutput,
        dto_cash::PaginatedSessionsOutput,
        dto_cash::PaginatedTransactionsOutput,
        dto_cash::SessionReportOutput,
        dto_cash::StoreReportOutput,

        // STOCK
        dto_stock::AddStockDto,
        dto_stock::ReduceStockDto,
        dto_stock::AdjustStockDto,
        dto_stock::UpdateMinStockDto,
        dto_stock::StockBalance,
        dto_stock::Stock,
        dto_stock::StockMovement,
        dto_stock::ResponseOutput,
        dto_stock::ResponseBalanceOutput,
        dto_stock::PaginatedStockOutput,
        dto_stock::PaginatedMovementOutput,
        dto_stock::PaginationMeta,
        dto_stock::StockQueryParams,
        dto_stock::MovementQueryParams,

        // STOCK TRANSFER
        dto_stock_transfer::CreateStockTransferDto,
        dto_stock_transfer::CreateStockTransferItemDto,
        dto_stock_transfer::ReceiveStockTransferDto,
        dto_stock_transfer::ReceiveStockTransferItemDto,
        dto_stock_transfer::StockTransfer,
        dto_stock_transfer::StockTransferItem,
        dto_stock_transfer::PaginatedStockTransferOutput,
        dto_stock_transfer::ResponseStockTransferOutput,
        dto_stock_transfer::PaginationMeta,
        dto_stock_transfer::StockTransferQueryParams,

        // RETURN & REFUND
        dto_return::CreateReturnDto,
        dto_return::CreateReturnItemDto,
        dto_return::ApproveReturnDto,
        dto_return::RejectReturnDto,
        dto_return::ReturnItem,
        dto_return::CashRefundRecord,
        dto_return::SalesReturn,
        dto_return::CashRefundRecord,
        dto_return::ReturnOutput,
        dto_return::PaginatedReturnOutput,
        dto_return::InvoiceLookupOrder,
        dto_return::InvoiceReturnableItem,
        dto_return::InvoiceLookup,
        dto_return::InvoiceLookupOutput,
        dto_return::AuditLog,
        dto_return::PaginatedAuditLogOutput,
        dto_return::ReturnQueryParams,
        dto_return::AuditLogQueryParams,
        dto_return::PaginationMeta,

        // STORE PRODUCT (POS)
        dto_store_product::StoreProduct,
        dto_store_product::StoreProductPaginatedOutput,
        dto_store_product::AssignStoreProductDto,
        dto_store_product::BulkAssignStoreProductDto,
        dto_store_product::UpdateStoreProductDto,
        dto_store_product::StoreProductMutationOutput,
        dto_store_product::BulkAssignOutput,
        dto_store_product::QueryParams,

        // CHECKOUT
        dto_checkout::CheckoutDto,
        dto_checkout::CheckoutItemDto,
        dto_checkout::Order,
        dto_checkout::CheckoutItemDto,
        dto_checkout::OrderItem,
        dto_checkout::Payment,
        dto_checkout::CheckoutDetail,
        dto_checkout::CheckoutResponse,
        dto_checkout::OrderResponse,
        dto_checkout::OrderDetailResponse,
        dto_checkout::OrderListResponse,
        dto_checkout::PaymentResponse,
        dto_checkout::PaginationMeta,
        dto_checkout::OrderQueryParams,

         // ORDER
        dto_order::Order,
        dto_order::OrderPaginatedOutput,
        // DASHBOARD
        dto_dashboard::DashboardSummary,
        dto_dashboard::StoreContribution,
        dto_dashboard::ResponseSummary,
        dto_dashboard::StorePerformance,
        dto_dashboard::ResponseStorePerformance,
        dto_dashboard::DailySalesPoint,
        dto_dashboard::SalesTrend,
        dto_dashboard::ResponseSalesTrend,
        // REPORT
        dto_report::ReportSummary,
        dto_report::DailyReportPoint,
        dto_report::TopProduct,
        dto_report::CategoryBreakdown,
        dto_report::PaymentMethodBreakdown,
        dto_report::ReportResult,
        dto_report::ResponseReport,
        dto_report::TransactionLine,
        dto_report::ReportTransaction,
        dto_report::PaginationMeta,
        dto_report::ResponseTransactions,
        // OWNER REPORT
        dto_owner_report::StoreSalesRow,
        dto_owner_report::ConsolidatedTotals,
        dto_owner_report::ProfitLoss,
        dto_owner_report::OwnerPaymentMethodRow,
        dto_owner_report::OwnerBestProductRow,
        dto_owner_report::CashierSalesRow,
        dto_owner_report::CashFlow,
        dto_owner_report::OwnerDailyPoint,
        dto_owner_report::OwnerReportResult,
        dto_owner_report::ResponseOwnerReport,
        dto_owner_report::StoreInventoryRow,
        dto_owner_report::InventoryValuation,
        dto_owner_report::ResponseInventoryValuation,
        // PUBLIC LANDING
        dto_landing::PublicStoreItem,
        dto_landing::PublicStores,
        dto_landing::ResponsePublicStores,
        dto_landing::PublicStoresQuery,

        // SUBSCRIBE
        dto_subscription::SubscribeDto,
        dto_subscription::PlanItem,
        dto_subscription::ActiveSubscription,
        dto_subscription::InvoiceItem,
        dto_subscription::SubscriptionOverview,
        dto_subscription::ResponsePlans,
        dto_subscription::ResponseOverview,
        dto_subscription::SubscribeResult,
        dto_subscription::ResponseSubscribe,
        dto_subscription::ResponseConfirmSubscription,
        // SUBSCRIBE — ADMIN (SUPER_ADMIN)
        dto_subscription::AdminPlanItem,
        dto_subscription::CreatePlanDto,
        dto_subscription::UpdatePlanDto,
        dto_subscription::ResponseAdminPlans,
        dto_subscription::ResponseAdminPlan,
        dto_subscription::ResponsePlanMessage,
        // SUBSCRIBE — QRIS DINAMIS (modal pembayaran)
        dto_platform_qris::PlatformQris,
        dto_platform_qris::UpdatePlatformQrisDto,
        dto_platform_qris::ResponsePlatformQris,
        dto_platform_qris::MessageOutput,
        dto_platform_qris::SubscribeQrisQuery,
        dto_platform_qris::SubscribeQris,
        dto_platform_qris::ResponseSubscribeQris,
        // FEATURE (aktivasi fitur dinamis berbasis langganan)
        dto_feature::FeatureItem,
        dto_feature::CreateFeatureDto,
        dto_feature::UpdateFeatureDto,
        dto_feature::FeatureQueryParams,
        dto_feature::PlanFeatureInput,
        dto_feature::UpdatePlanFeaturesDto,
        dto_feature::PlanFeatureItem,
        dto_feature::PlanFeatures,
        dto_feature::ActiveFeatureItem,
        dto_feature::ActiveFeatureOverview,
        dto_feature::ResponseFeatureList,
        dto_feature::ResponseFeature,
        dto_feature::ResponsePlanFeatures,
        dto_feature::ResponseActiveFeatures,
        dto_feature::ResponseMessage,
        // SUPER ADMIN
        dto_super_admin::RegistrantItem,
        dto_super_admin::RegisteredStoreItem,
        dto_super_admin::SubscriberItem,
        dto_super_admin::Summary,
        dto_super_admin::SuperAdminPaginationMeta,
        dto_super_admin::ResponseSummary,
        dto_super_admin::ResponseRegistrants,
        dto_super_admin::ResponseStores,
        dto_super_admin::ResponseSubscribers,
        dto_super_admin::RegistrantQueryParams,
        dto_super_admin::StoreQueryParams,
        dto_super_admin::SubscriberQueryParams,
        dto_super_admin::GlobalTransactionItem,
        dto_super_admin::StoreTransactionTotal,
        dto_super_admin::DailyTransactionPoint,
        dto_super_admin::TransactionOverview,
        dto_super_admin::ResponseTransactionOverview,
        dto_super_admin::ComponentStatus,
        dto_super_admin::SystemErrorItem,
        dto_super_admin::SystemMonitoring,
        dto_super_admin::ResponseSystemMonitoring,

        // DATABASE BACKUP (SUPER_ADMIN)
        dto_database_backup::BackupFileItem,
        dto_database_backup::ResponseBackupList,
        dto_database_backup::ResponseBackup,
        dto_database_backup::ResponseBackupDeleted,

        // COMPLAINT
        dto_complaint::CreateComplaintDto,
        dto_complaint::UpdateComplaintDto,
        dto_complaint::ComplaintItem,
        dto_complaint::ResponseOutput,
        dto_complaint::ResponseUpdateOutput,
        dto_complaint::PaginatedOutput,
        dto_complaint::QueryParams,

        // NOTIFICATION CENTER
        dto_notification::NotificationItem,
        dto_notification::NotificationPaginatedOutput,
        dto_notification::NotificationUnreadCount,
        dto_notification::NotificationMessageOutput,
        dto_notification::NotificationQueryParams,
        dto_notification::BroadcastNotificationDto,
        dto_notification::BroadcastNotificationOutput,

        // ERROR
        api_error::ErrorBody,
    )),
    tags(
        (name = "Authentication", description = "User registration, login, refresh token, and logout endpoints"),
        (name = "User", description = "User management endpoints"),
        (name = "Store", description = "Store management endpoints"),
        (name = "Category", description = "Category management endpoints"),
        (name = "Debt", description = "Customer debt (receivable) and installment payment endpoints"),
        (name = "Payment Method", description = "Payment method management endpoints per store"),
        (name = "Discount", description = "Discount management endpoints per store"),
        (name = "Membership Tier", description = "Membership tier management endpoints per store"),
        (name = "Store Setting", description = "Store settings (tax and receipt) endpoints"),
        (name = "Product", description = "Product and inventory management endpoints"),
        (name = "Store Product", description = "Store product endpoints for the POS menu: products with per-store price and stock"),
        (name = "Stock", description = "Store stock endpoints: add, reduce, adjust (opname), minimum stock, and stock movement history"),
        (name = "Stock Transfer", description = "Transfer stock between stores: create (PENDING), send (deduct source), receive (add destination), and cancel"),
        (name = "Cart", description = "POS cart endpoints: create cart, add/update/remove items, clear cart, and cart totals"),
        (name = "Checkout",description = "Checkout transactions, order creation, and payment processing"),
        (name = "Order", description = "Order list endpoints with search, sorting, and pagination"),
        (name = "Dashboard", description = "Dashboard summary, store performance, and daily sales trend"),
        (name = "Report", description = "Sales reports: totals vs previous period, daily sales, top products, categories, payment methods, and transaction history"),
        (name = "Owner Report", description = "Laporan konsolidasi multi-toko untuk OWNER: penjualan per toko, laba rugi (HPP, laba kotor, laba bersih), metode pembayaran, arus kas, produk terlaris, performa kasir, dan valuasi stok"),
        (name = "Public Landing", description = "Data publik halaman landing: paket langganan aktif dan daftar toko terbaru"),
        (name = "Subscribe", description = "Subscription plans, active plan overview, invoice history, and plan purchase/change"),
        (name = "Feature", description = "Katalog fitur dinamis dan pemetaan fitur ke paket langganan (aktivasi fitur berbasis langganan)"),
        (name = "Super Admin", description = "Data platform lintas tenant untuk SUPER_ADMIN: ringkasan, pendaftar, dan toko terdaftar"),
        (name = "Database Backup", description = "Backup database PostgreSQL untuk SUPER_ADMIN: buat, daftar, unduh, dan hapus berkas backup"),
        (name = "Complaint", description = "Tiket pengaduan pengguna (OWNER/MANAGER/CASHIER) dan penindaklanjutan oleh SUPER_ADMIN"),
        (name = "Notification", description = "Notification center semua user: daftar notifikasi milik sendiri, jumlah belum dibaca, dan tandai dibaca. Halaman manajemen notifikasi tersedia untuk SUPER_ADMIN."),
        (name = "Customer", description = "Customer management endpoints"),
        (name = "Supplier", description = "Owner-level supplier master data shared across the owner's stores: CRUD, search, active status, and summary"),
        (name = "Loyalty", description = "Membership & loyalty points: owner-level member master data, point earn/redeem/reversal ledger, owner loyalty settings, and checkout integration"),        (name = "Store Expense", description = "Store expense (operational spending) management endpoints per store"),
        (name = "Cash Management", description = "Store-level cash register, cash session open/close, cash in/out, expense, refund, cash sales, and cash reports"),
        (name = "Return & Refund", description = "Sales return by invoice: partial/full return, manager approval, refund (cash/transfer/other), stock by condition (restock/quarantine/damaged), audit log"),
        (name = "Attendance", description = "Employee attendance endpoints: list, manual entry, self check-in/check-out, and correction"),
        (name = "Employee",description = "Employee and store employee management endpoints"),
        (name = "Face Recognition", description = "Face Recognition management endpoints"),
        (name = "Face Anti Spoofing", description = "Face Anti Spoofing management endpoints"),
        (name = "API Key", description = "API key management endpoints"),
        (name = "Email", description = "Email endpoints"),
    ),
    security(
        ("api_key" = []),
        ("bearer_auth" = [])
    ),
    modifiers(&SecurityAddon)
)]
pub struct ApiDoc;

pub struct SecurityAddon;

impl Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = openapi.components.as_mut() {
            components.add_security_scheme(
                "api_key",
                SecurityScheme::ApiKey(ApiKey::Header(ApiKeyValue::new("x-api-key"))),
            );

            components.add_security_scheme(
                "bearer_auth",
                SecurityScheme::Http(Http::new(HttpAuthScheme::Bearer)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn includes_database_backup_endpoints() {
        let document = ApiDoc::openapi();

        let collection = document
            .paths
            .paths
            .get("/api/web/super-admin/database-backups")
            .expect("backup collection path should exist");
        assert!(collection.get.is_some());
        assert!(collection.post.is_some());

        let item = document
            .paths
            .paths
            .get("/api/web/super-admin/database-backups/{file_name}")
            .expect("backup item path should exist");
        assert!(item.get.is_some());
        assert!(item.delete.is_some());
    }
}
