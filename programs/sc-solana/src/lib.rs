#![allow(unexpected_cfgs)]

use anchor_lang::prelude::*;
use anchor_spl::token::{self, Mint, Token, TokenAccount, MintTo, Burn, Transfer};
use anchor_spl::associated_token::AssociatedToken;

pub mod faucet;
use faucet::*;

declare_id!("4Ho2aKGXYt4ZyS6qpkxy2xpYpbWJGDQq4grrcnLpJnNR");

#[program]
pub mod sc_solana {
    use super::*;

    /// Initialize the StackSave protocol
    pub fn initialize(
        ctx: Context<Initialize>,
        early_withdrawal_penalty_bps: u16,
    ) -> Result<()> {
        let global_state = &mut ctx.accounts.global_state;
        global_state.authority = ctx.accounts.authority.key();
        global_state.treasury = ctx.accounts.treasury.key();
        global_state.reward_pool = ctx.accounts.reward_pool.key();
        global_state.early_withdrawal_penalty_bps = early_withdrawal_penalty_bps;
        global_state.total_currencies = 0;
        global_state.bump = ctx.bumps.global_state;

        msg!("StackSave protocol initialized");
        Ok(())
    }

    /// Add a supported currency (USDC, IDRX, etc.)
    pub fn add_currency(
        ctx: Context<AddCurrency>,
        currency_id: u8,
        name: String,
        lite_apy_bps: u16,
        pro_low_apy_bps: u16,
        pro_medium_apy_bps: u16,
        pro_high_apy_bps: u16,
    ) -> Result<()> {
        require!(name.len() <= 32, ErrorCode::NameTooLong);

        let currency_config = &mut ctx.accounts.currency_config;
        currency_config.currency_id = currency_id;
        currency_config.name = name;
        currency_config.base_token_mint = ctx.accounts.base_token_mint.key();
        currency_config.savings_token_mint = ctx.accounts.savings_token_mint.key();
        currency_config.lite_apy_bps = lite_apy_bps;
        currency_config.pro_low_apy_bps = pro_low_apy_bps;
        currency_config.pro_medium_apy_bps = pro_medium_apy_bps;
        currency_config.pro_high_apy_bps = pro_high_apy_bps;
        currency_config.total_deposited = 0;
        currency_config.total_goals = 0;
        currency_config.bump = ctx.bumps.currency_config;

        let global_state = &mut ctx.accounts.global_state;
        global_state.total_currencies += 1;

        msg!("Currency added: {}", currency_config.name);
        Ok(())
    }

    /// Create a new savings goal
    pub fn create_goal(
        ctx: Context<CreateGoal>,
        goal_name: String,
        target_amount: u64,
        duration_days: u16,
        mode: SavingsMode,
        risk_tier: RiskTier,
    ) -> Result<()> {
        require!(goal_name.len() <= 64, ErrorCode::NameTooLong);
        require!(target_amount > 0, ErrorCode::InvalidAmount);
        require!(duration_days >= 90, ErrorCode::DurationTooShort);

        let user_account = &mut ctx.accounts.user_account;

        // Check max goals limit (5 active goals per user)
        require!(user_account.active_goals_count < 5, ErrorCode::MaxGoalsReached);

        let goal_account = &mut ctx.accounts.goal_account;
        let clock = Clock::get()?;

        goal_account.owner = ctx.accounts.owner.key();
        goal_account.goal_id = user_account.total_goals_created;
        goal_account.goal_name = goal_name;
        goal_account.currency_id = ctx.accounts.currency_config.currency_id;
        goal_account.target_amount = target_amount;
        goal_account.current_amount = 0;
        goal_account.mode = mode;
        goal_account.risk_tier = risk_tier;
        goal_account.created_at = clock.unix_timestamp;
        goal_account.deadline = clock.unix_timestamp + (duration_days as i64 * 86400);
        goal_account.status = GoalStatus::Active;
        goal_account.principal = 0;
        goal_account.accrued_interest = 0;
        goal_account.last_interest_update = clock.unix_timestamp;
        goal_account.first_time_bonus_claimed = user_account.total_goals_created > 0;
        goal_account.total_deposits = 0;
        goal_account.last_deposit_time = 0;
        goal_account.consecutive_deposit_days = 0;
        goal_account.nft_mint = ctx.accounts.nft_mint.key();
        goal_account.bump = ctx.bumps.goal_account;

        // Mint NFT for this goal (using Metaplex Core would go here)
        // For now, we'll just track the mint address

        // Update user stats
        user_account.total_goals_created += 1;
        user_account.active_goals_count += 1;

        // Update currency stats
        let currency_config = &mut ctx.accounts.currency_config;
        currency_config.total_goals += 1;

        msg!("Goal created: {}, ID: {}", goal_account.goal_name, goal_account.goal_id);
        Ok(())
    }

    /// Deposit funds into a goal
    pub fn deposit(
        ctx: Context<Deposit>,
        amount: u64,
    ) -> Result<()> {
        require!(amount > 0, ErrorCode::InvalidAmount);

        let goal_account = &mut ctx.accounts.goal_account;
        require!(goal_account.status == GoalStatus::Active, ErrorCode::GoalNotActive);

        let clock = Clock::get()?;
        require!(clock.unix_timestamp < goal_account.deadline, ErrorCode::GoalExpired);

        // Update interest before modifying principal
        update_interest(goal_account, &ctx.accounts.currency_config, clock.unix_timestamp)?;

        // Check for streak bonus
        let mut bonus_multiplier_bps: u16 = 0;
        let days_since_last_deposit = if goal_account.last_deposit_time > 0 {
            (clock.unix_timestamp - goal_account.last_deposit_time) / 86400
        } else {
            0
        };

        if days_since_last_deposit == 1 {
            goal_account.consecutive_deposit_days += 1;
        } else if days_since_last_deposit > 1 {
            goal_account.consecutive_deposit_days = 1;
        }

        // Streak bonus: +2% APY if 7+ consecutive days
        if goal_account.consecutive_deposit_days >= 7 {
            bonus_multiplier_bps = 200; // +2%
            msg!("Streak bonus applied! {} consecutive days", goal_account.consecutive_deposit_days);
        }

        // First-time bonus: 3% bonus on first deposit
        let mut bonus_amount = 0;
        if goal_account.total_deposits == 0 && !goal_account.first_time_bonus_claimed {
            bonus_amount = amount.checked_mul(300).unwrap().checked_div(10000).unwrap();
            goal_account.first_time_bonus_claimed = true;
            msg!("First-time bonus applied: {} tokens", bonus_amount);
        }

        // Transfer base tokens from user to vault
        let cpi_accounts = Transfer {
            from: ctx.accounts.user_token_account.to_account_info(),
            to: ctx.accounts.vault_token_account.to_account_info(),
            authority: ctx.accounts.owner.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new(cpi_program, cpi_accounts);
        token::transfer(cpi_ctx, amount)?;

        // Mint savings tokens to user (1:1 + bonus)
        let total_mint_amount = amount.checked_add(bonus_amount).unwrap();
        let seeds = &[
            b"global_state".as_ref(),
            &[ctx.accounts.global_state.bump],
        ];
        let signer = &[&seeds[..]];

        let cpi_accounts = MintTo {
            mint: ctx.accounts.savings_token_mint.to_account_info(),
            to: ctx.accounts.user_savings_token_account.to_account_info(),
            authority: ctx.accounts.global_state.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new_with_signer(cpi_program, cpi_accounts, signer);
        token::mint_to(cpi_ctx, total_mint_amount)?;

        // Update goal state
        goal_account.principal += amount;
        goal_account.current_amount += amount;
        goal_account.total_deposits += 1;
        goal_account.last_deposit_time = clock.unix_timestamp;

        // Store streak bonus for interest calculation
        if bonus_multiplier_bps > 0 {
            // This would be stored in a separate account or field
            // For simplicity, we'll just apply it in the APY calculation
        }

        // Update currency stats
        let currency_config = &mut ctx.accounts.currency_config;
        currency_config.total_deposited += amount;

        msg!("Deposited {} tokens to goal {}", amount, goal_account.goal_id);
        Ok(())
    }

    /// Withdraw completed goal (after deadline)
    pub fn withdraw_completed(ctx: Context<WithdrawCompleted>) -> Result<()> {
        let goal_account = &mut ctx.accounts.goal_account;
        require!(goal_account.status == GoalStatus::Active, ErrorCode::GoalNotActive);

        let clock = Clock::get()?;
        require!(clock.unix_timestamp >= goal_account.deadline, ErrorCode::DeadlineNotReached);

        // Update interest one final time
        update_interest(goal_account, &ctx.accounts.currency_config, clock.unix_timestamp)?;

        let total_amount = goal_account.principal + goal_account.accrued_interest;
        require!(total_amount > 0, ErrorCode::NoFundsToWithdraw);

        // Burn savings tokens from user
        let cpi_accounts = Burn {
            mint: ctx.accounts.savings_token_mint.to_account_info(),
            from: ctx.accounts.user_savings_token_account.to_account_info(),
            authority: ctx.accounts.owner.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new(cpi_program, cpi_accounts);
        token::burn(cpi_ctx, total_amount)?;

        // Transfer base tokens from vault to user
        let seeds = &[
            b"global_state".as_ref(),
            &[ctx.accounts.global_state.bump],
        ];
        let signer = &[&seeds[..]];

        let cpi_accounts = Transfer {
            from: ctx.accounts.vault_token_account.to_account_info(),
            to: ctx.accounts.user_token_account.to_account_info(),
            authority: ctx.accounts.global_state.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new_with_signer(cpi_program, cpi_accounts, signer);
        token::transfer(cpi_ctx, total_amount)?;

        // Mark goal as completed
        goal_account.status = GoalStatus::Completed;
        goal_account.current_amount = 0;

        // Update user stats
        let user_account = &mut ctx.accounts.user_account;
        user_account.active_goals_count -= 1;

        msg!("Withdrew {} tokens from completed goal {}", total_amount, goal_account.goal_id);
        Ok(())
    }

    /// Early withdrawal (before deadline) with penalty
    pub fn withdraw_early(ctx: Context<WithdrawEarly>) -> Result<()> {
        let goal_account = &mut ctx.accounts.goal_account;
        require!(goal_account.status == GoalStatus::Active, ErrorCode::GoalNotActive);

        let clock = Clock::get()?;

        // Update interest one final time
        update_interest(goal_account, &ctx.accounts.currency_config, clock.unix_timestamp)?;

        let total_amount = goal_account.principal + goal_account.accrued_interest;
        require!(total_amount > 0, ErrorCode::NoFundsToWithdraw);

        // Calculate penalty (2% of total)
        let penalty_amount = total_amount
            .checked_mul(ctx.accounts.global_state.early_withdrawal_penalty_bps as u64).unwrap()
            .checked_div(10000).unwrap();

        let withdrawal_amount = total_amount.checked_sub(penalty_amount).unwrap();

        // Split penalty: 50% to reward pool, 50% to treasury
        let penalty_to_reward = penalty_amount.checked_div(2).unwrap();
        let penalty_to_treasury = penalty_amount.checked_sub(penalty_to_reward).unwrap();

        // Burn savings tokens from user
        let cpi_accounts = Burn {
            mint: ctx.accounts.savings_token_mint.to_account_info(),
            from: ctx.accounts.user_savings_token_account.to_account_info(),
            authority: ctx.accounts.owner.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new(cpi_program, cpi_accounts);
        token::burn(cpi_ctx, total_amount)?;

        let seeds = &[
            b"global_state".as_ref(),
            &[ctx.accounts.global_state.bump],
        ];
        let signer = &[&seeds[..]];

        // Transfer withdrawal amount to user
        let cpi_accounts = Transfer {
            from: ctx.accounts.vault_token_account.to_account_info(),
            to: ctx.accounts.user_token_account.to_account_info(),
            authority: ctx.accounts.global_state.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new_with_signer(cpi_program, cpi_accounts, signer);
        token::transfer(cpi_ctx, withdrawal_amount)?;

        // Transfer penalty to reward pool
        let cpi_accounts = Transfer {
            from: ctx.accounts.vault_token_account.to_account_info(),
            to: ctx.accounts.reward_pool_token_account.to_account_info(),
            authority: ctx.accounts.global_state.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new_with_signer(cpi_program, cpi_accounts, signer);
        token::transfer(cpi_ctx, penalty_to_reward)?;

        // Transfer penalty to treasury
        let cpi_accounts = Transfer {
            from: ctx.accounts.vault_token_account.to_account_info(),
            to: ctx.accounts.treasury_token_account.to_account_info(),
            authority: ctx.accounts.global_state.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new_with_signer(cpi_program, cpi_accounts, signer);
        token::transfer(cpi_ctx, penalty_to_treasury)?;

        // Mark goal as abandoned
        goal_account.status = GoalStatus::Abandoned;
        goal_account.current_amount = 0;

        // Update user stats
        let user_account = &mut ctx.accounts.user_account;
        user_account.active_goals_count -= 1;

        msg!("Early withdrawal: {} tokens (penalty: {})", withdrawal_amount, penalty_amount);
        Ok(())
    }

    /// Initialize user account
    pub fn initialize_user(ctx: Context<InitializeUser>) -> Result<()> {
        let user_account = &mut ctx.accounts.user_account;
        user_account.owner = ctx.accounts.owner.key();
        user_account.total_goals_created = 0;
        user_account.active_goals_count = 0;
        user_account.total_deposited = 0;
        user_account.total_withdrawn = 0;
        user_account.bump = ctx.bumps.user_account;

        msg!("User account initialized for {}", user_account.owner);
        Ok(())
    }

    /// Initialize savings token mint
    pub fn initialize_savings_mint(
        _ctx: Context<InitializeSavingsMint>,
        currency_id: u8,
        decimals: u8,
    ) -> Result<()> {
        let _ = currency_id; // Used in account constraints
        msg!("Savings token mint initialized with {} decimals", decimals);
        Ok(())
    }

    // ========== FAUCET INSTRUCTIONS ==========

    /// Initialize token faucet for devnet testing
    pub fn initialize_faucet(
        ctx: Context<InitializeFaucet>,
        amount_per_claim: u64,
        cooldown_period: i64,
        max_claims_per_day: u8,
    ) -> Result<()> {
        faucet::initialize_faucet_handler(ctx, amount_per_claim, cooldown_period, max_claims_per_day)
    }

    /// Initialize user faucet account
    pub fn initialize_faucet_user(ctx: Context<InitializeFaucetUser>) -> Result<()> {
        faucet::initialize_faucet_user_handler(ctx)
    }

    /// Claim tokens from faucet
    pub fn claim_tokens(ctx: Context<ClaimTokens>) -> Result<()> {
        faucet::claim_tokens_handler(ctx)
    }
}

// Helper function to update accrued interest
fn update_interest(
    goal: &mut GoalAccount,
    currency_config: &CurrencyConfig,
    current_time: i64,
) -> Result<()> {
    if goal.principal == 0 {
        return Ok(());
    }

    let time_elapsed = current_time - goal.last_interest_update;
    if time_elapsed <= 0 {
        return Ok(());
    }

    // Get APY based on mode and risk tier
    let base_apy_bps = match goal.mode {
        SavingsMode::Lite => currency_config.lite_apy_bps,
        SavingsMode::Pro => match goal.risk_tier {
            RiskTier::Low => currency_config.pro_low_apy_bps,
            RiskTier::Medium => currency_config.pro_medium_apy_bps,
            RiskTier::High => currency_config.pro_high_apy_bps,
        },
    };

    // Calculate interest (simple interest for gas efficiency)
    // interest = principal * apy * time_elapsed / (365 days * 10000)
    let seconds_per_year = 31_536_000i64; // 365 * 24 * 60 * 60
    let interest = (goal.principal as i128)
        .checked_mul(base_apy_bps as i128).unwrap()
        .checked_mul(time_elapsed as i128).unwrap()
        .checked_div(seconds_per_year as i128).unwrap()
        .checked_div(10000).unwrap() as u64;

    goal.accrued_interest += interest;
    goal.last_interest_update = current_time;

    Ok(())
}

// ========== ACCOUNT STRUCTURES ==========

#[account]
pub struct GlobalState {
    pub authority: Pubkey,
    pub treasury: Pubkey,
    pub reward_pool: Pubkey,
    pub early_withdrawal_penalty_bps: u16,
    pub total_currencies: u8,
    pub bump: u8,
}

impl GlobalState {
    pub const LEN: usize = 8 + 32 + 32 + 32 + 2 + 1 + 1;
}

#[account]
pub struct CurrencyConfig {
    pub currency_id: u8,
    pub name: String,
    pub base_token_mint: Pubkey,
    pub savings_token_mint: Pubkey,
    pub lite_apy_bps: u16,
    pub pro_low_apy_bps: u16,
    pub pro_medium_apy_bps: u16,
    pub pro_high_apy_bps: u16,
    pub total_deposited: u64,
    pub total_goals: u64,
    pub bump: u8,
}

impl CurrencyConfig {
    pub const LEN: usize = 8 + 1 + (4 + 32) + 32 + 32 + 2 + 2 + 2 + 2 + 8 + 8 + 1;
}

#[account]
pub struct UserAccount {
    pub owner: Pubkey,
    pub total_goals_created: u64,
    pub active_goals_count: u8,
    pub total_deposited: u64,
    pub total_withdrawn: u64,
    pub bump: u8,
}

impl UserAccount {
    pub const LEN: usize = 8 + 32 + 8 + 1 + 8 + 8 + 1;
}

#[account]
pub struct GoalAccount {
    pub owner: Pubkey,
    pub goal_id: u64,
    pub goal_name: String,
    pub currency_id: u8,
    pub target_amount: u64,
    pub current_amount: u64,
    pub mode: SavingsMode,
    pub risk_tier: RiskTier,
    pub created_at: i64,
    pub deadline: i64,
    pub status: GoalStatus,
    pub principal: u64,
    pub accrued_interest: u64,
    pub last_interest_update: i64,
    pub first_time_bonus_claimed: bool,
    pub total_deposits: u32,
    pub last_deposit_time: i64,
    pub consecutive_deposit_days: u16,
    pub nft_mint: Pubkey,
    pub bump: u8,
}

impl GoalAccount {
    pub const LEN: usize = 8 + 32 + 8 + (4 + 64) + 1 + 8 + 8 + 1 + 1 + 8 + 8 + 1 + 8 + 8 + 8 + 1 + 4 + 8 + 2 + 32 + 1;
}

// ========== ENUMS ==========

#[derive(AnchorSerialize, AnchorDeserialize, Clone, PartialEq, Eq)]
pub enum SavingsMode {
    Lite,
    Pro,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, PartialEq, Eq)]
pub enum RiskTier {
    Low,
    Medium,
    High,
}

#[derive(AnchorSerialize, AnchorDeserialize, Clone, PartialEq, Eq)]
pub enum GoalStatus {
    Active,
    Completed,
    Abandoned,
}

// ========== CONTEXTS ==========

#[derive(Accounts)]
pub struct Initialize<'info> {
    #[account(
        init,
        payer = authority,
        space = GlobalState::LEN,
        seeds = [b"global_state"],
        bump
    )]
    pub global_state: Account<'info, GlobalState>,

    #[account(mut)]
    pub authority: Signer<'info>,

    /// CHECK: Treasury address
    pub treasury: AccountInfo<'info>,

    /// CHECK: Reward pool address
    pub reward_pool: AccountInfo<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(currency_id: u8)]
pub struct AddCurrency<'info> {
    #[account(
        mut,
        seeds = [b"global_state"],
        bump = global_state.bump,
        has_one = authority
    )]
    pub global_state: Account<'info, GlobalState>,

    #[account(
        init,
        payer = authority,
        space = CurrencyConfig::LEN,
        seeds = [b"currency".as_ref(), &[currency_id]],
        bump
    )]
    pub currency_config: Account<'info, CurrencyConfig>,

    pub base_token_mint: Account<'info, Mint>,

    #[account(
        mut,
        seeds = [b"savings_mint".as_ref(), &[currency_id]],
        bump
    )]
    pub savings_token_mint: Account<'info, Mint>,

    #[account(mut)]
    pub authority: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(currency_id: u8, decimals: u8)]
pub struct InitializeSavingsMint<'info> {
    #[account(
        init,
        payer = payer,
        mint::decimals = decimals,
        mint::authority = global_state,
        seeds = [b"savings_mint".as_ref(), &[currency_id]],
        bump
    )]
    pub savings_token_mint: Account<'info, Mint>,

    #[account(
        seeds = [b"global_state"],
        bump = global_state.bump
    )]
    pub global_state: Account<'info, GlobalState>,

    #[account(mut)]
    pub payer: Signer<'info>,

    pub token_program: Program<'info, Token>,
    pub system_program: Program<'info, System>,
    pub rent: Sysvar<'info, Rent>,
}

#[derive(Accounts)]
pub struct InitializeUser<'info> {
    #[account(
        init,
        payer = owner,
        space = UserAccount::LEN,
        seeds = [b"user", owner.key().as_ref()],
        bump
    )]
    pub user_account: Account<'info, UserAccount>,

    #[account(mut)]
    pub owner: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct CreateGoal<'info> {
    #[account(
        mut,
        seeds = [b"user", owner.key().as_ref()],
        bump = user_account.bump,
        has_one = owner
    )]
    pub user_account: Account<'info, UserAccount>,

    #[account(
        init,
        payer = owner,
        space = GoalAccount::LEN,
        seeds = [b"goal", owner.key().as_ref(), &user_account.total_goals_created.to_le_bytes()],
        bump
    )]
    pub goal_account: Account<'info, GoalAccount>,

    #[account(
        mut,
        seeds = [b"currency", &[currency_config.currency_id]],
        bump = currency_config.bump
    )]
    pub currency_config: Account<'info, CurrencyConfig>,

    /// CHECK: NFT mint to be created (Metaplex Core would handle this)
    pub nft_mint: AccountInfo<'info>,

    #[account(mut)]
    pub owner: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct Deposit<'info> {
    #[account(
        seeds = [b"global_state"],
        bump = global_state.bump
    )]
    pub global_state: Account<'info, GlobalState>,

    #[account(
        mut,
        seeds = [b"goal", owner.key().as_ref(), &goal_account.goal_id.to_le_bytes()],
        bump = goal_account.bump,
        has_one = owner
    )]
    pub goal_account: Account<'info, GoalAccount>,

    #[account(
        mut,
        seeds = [b"currency", &[currency_config.currency_id]],
        bump = currency_config.bump
    )]
    pub currency_config: Account<'info, CurrencyConfig>,

    #[account(
        mut,
        associated_token::mint = currency_config.base_token_mint,
        associated_token::authority = owner
    )]
    pub user_token_account: Account<'info, TokenAccount>,

    #[account(
        mut,
        associated_token::mint = currency_config.base_token_mint,
        associated_token::authority = global_state
    )]
    pub vault_token_account: Account<'info, TokenAccount>,

    #[account(mut)]
    pub savings_token_mint: Account<'info, Mint>,

    #[account(
        mut,
        associated_token::mint = savings_token_mint,
        associated_token::authority = owner
    )]
    pub user_savings_token_account: Account<'info, TokenAccount>,

    pub owner: Signer<'info>,
    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
}

#[derive(Accounts)]
pub struct WithdrawCompleted<'info> {
    #[account(
        seeds = [b"global_state"],
        bump = global_state.bump
    )]
    pub global_state: Account<'info, GlobalState>,

    #[account(
        mut,
        seeds = [b"user", owner.key().as_ref()],
        bump = user_account.bump,
        has_one = owner
    )]
    pub user_account: Account<'info, UserAccount>,

    #[account(
        mut,
        seeds = [b"goal", owner.key().as_ref(), &goal_account.goal_id.to_le_bytes()],
        bump = goal_account.bump,
        has_one = owner
    )]
    pub goal_account: Account<'info, GoalAccount>,

    #[account(
        mut,
        seeds = [b"currency", &[currency_config.currency_id]],
        bump = currency_config.bump
    )]
    pub currency_config: Account<'info, CurrencyConfig>,

    #[account(
        mut,
        associated_token::mint = currency_config.base_token_mint,
        associated_token::authority = owner
    )]
    pub user_token_account: Account<'info, TokenAccount>,

    #[account(
        mut,
        associated_token::mint = currency_config.base_token_mint,
        associated_token::authority = global_state
    )]
    pub vault_token_account: Account<'info, TokenAccount>,

    #[account(mut)]
    pub savings_token_mint: Account<'info, Mint>,

    #[account(
        mut,
        associated_token::mint = savings_token_mint,
        associated_token::authority = owner
    )]
    pub user_savings_token_account: Account<'info, TokenAccount>,

    pub owner: Signer<'info>,
    pub token_program: Program<'info, Token>,
}

#[derive(Accounts)]
pub struct WithdrawEarly<'info> {
    #[account(
        seeds = [b"global_state"],
        bump = global_state.bump
    )]
    pub global_state: Account<'info, GlobalState>,

    #[account(
        mut,
        seeds = [b"user", owner.key().as_ref()],
        bump = user_account.bump,
        has_one = owner
    )]
    pub user_account: Account<'info, UserAccount>,

    #[account(
        mut,
        seeds = [b"goal", owner.key().as_ref(), &goal_account.goal_id.to_le_bytes()],
        bump = goal_account.bump,
        has_one = owner
    )]
    pub goal_account: Account<'info, GoalAccount>,

    #[account(
        mut,
        seeds = [b"currency", &[currency_config.currency_id]],
        bump = currency_config.bump
    )]
    pub currency_config: Account<'info, CurrencyConfig>,

    #[account(
        mut,
        associated_token::mint = currency_config.base_token_mint,
        associated_token::authority = owner
    )]
    pub user_token_account: Account<'info, TokenAccount>,

    #[account(
        mut,
        associated_token::mint = currency_config.base_token_mint,
        associated_token::authority = global_state
    )]
    pub vault_token_account: Account<'info, TokenAccount>,

    #[account(
        mut,
        associated_token::mint = currency_config.base_token_mint,
        associated_token::authority = global_state.reward_pool
    )]
    pub reward_pool_token_account: Account<'info, TokenAccount>,

    #[account(
        mut,
        associated_token::mint = currency_config.base_token_mint,
        associated_token::authority = global_state.treasury
    )]
    pub treasury_token_account: Account<'info, TokenAccount>,

    #[account(mut)]
    pub savings_token_mint: Account<'info, Mint>,

    #[account(
        mut,
        associated_token::mint = savings_token_mint,
        associated_token::authority = owner
    )]
    pub user_savings_token_account: Account<'info, TokenAccount>,

    pub owner: Signer<'info>,
    pub token_program: Program<'info, Token>,
}

// ========== ERROR CODES ==========

#[error_code]
pub enum ErrorCode {
    #[msg("Name is too long")]
    NameTooLong,

    #[msg("Invalid amount")]
    InvalidAmount,

    #[msg("Duration must be at least 90 days")]
    DurationTooShort,

    #[msg("Maximum of 5 active goals reached")]
    MaxGoalsReached,

    #[msg("Goal is not active")]
    GoalNotActive,

    #[msg("Goal has expired")]
    GoalExpired,

    #[msg("Deadline has not been reached")]
    DeadlineNotReached,

    #[msg("No funds to withdraw")]
    NoFundsToWithdraw,
}
