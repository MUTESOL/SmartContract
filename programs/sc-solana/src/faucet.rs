use anchor_lang::prelude::*;
use anchor_spl::token::{self, Mint, Token, TokenAccount, MintTo};

#[account]
pub struct FaucetConfig {
    pub authority: Pubkey,
    pub token_mint: Pubkey,
    pub amount_per_claim: u64,
    pub cooldown_period: i64,
    pub max_claims_per_day: u8,
    pub bump: u8,
}

impl FaucetConfig {
    pub const LEN: usize = 8 + 32 + 32 + 8 + 8 + 1 + 1;
}

#[account]
pub struct UserFaucetAccount {
    pub owner: Pubkey,
    pub last_claim_time: i64,
    pub claims_today: u8,
    pub last_claim_day: i64,
    pub total_claims: u64,
    pub bump: u8,
}

impl UserFaucetAccount {
    pub const LEN: usize = 8 + 32 + 8 + 1 + 8 + 8 + 1;
}

#[derive(Accounts)]
pub struct InitializeFaucet<'info> {
    #[account(
        init,
        payer = authority,
        space = FaucetConfig::LEN,
        seeds = [b"faucet", token_mint.key().as_ref()],
        bump
    )]
    pub faucet_config: Account<'info, FaucetConfig>,

    pub token_mint: Account<'info, Mint>,

    #[account(mut)]
    pub authority: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct InitializeFaucetUser<'info> {
    #[account(
        init,
        payer = owner,
        space = UserFaucetAccount::LEN,
        seeds = [b"faucet_user", owner.key().as_ref(), faucet_config.token_mint.as_ref()],
        bump
    )]
    pub user_faucet_account: Account<'info, UserFaucetAccount>,

    #[account(
        seeds = [b"faucet", faucet_config.token_mint.as_ref()],
        bump = faucet_config.bump
    )]
    pub faucet_config: Account<'info, FaucetConfig>,

    #[account(mut)]
    pub owner: Signer<'info>,

    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct ClaimTokens<'info> {
    #[account(
        mut,
        seeds = [b"faucet_user", owner.key().as_ref(), faucet_config.token_mint.as_ref()],
        bump = user_faucet_account.bump,
        has_one = owner
    )]
    pub user_faucet_account: Account<'info, UserFaucetAccount>,

    #[account(
        seeds = [b"faucet", faucet_config.token_mint.as_ref()],
        bump = faucet_config.bump
    )]
    pub faucet_config: Account<'info, FaucetConfig>,

    #[account(mut)]
    pub token_mint: Account<'info, Mint>,

    #[account(
        mut,
        constraint = user_token_account.owner == owner.key()
    )]
    pub user_token_account: Account<'info, TokenAccount>,

    pub owner: Signer<'info>,
    pub token_program: Program<'info, Token>,
}

pub fn initialize_faucet_handler(
    ctx: Context<InitializeFaucet>,
    amount_per_claim: u64,
    cooldown_period: i64,
    max_claims_per_day: u8,
) -> Result<()> {
    let faucet_config = &mut ctx.accounts.faucet_config;
    faucet_config.authority = ctx.accounts.authority.key();
    faucet_config.token_mint = ctx.accounts.token_mint.key();
    faucet_config.amount_per_claim = amount_per_claim;
    faucet_config.cooldown_period = cooldown_period;
    faucet_config.max_claims_per_day = max_claims_per_day;
    faucet_config.bump = ctx.bumps.faucet_config;

    msg!("Faucet initialized for token: {}", faucet_config.token_mint);
    Ok(())
}

pub fn initialize_faucet_user_handler(ctx: Context<InitializeFaucetUser>) -> Result<()> {
    let user_faucet_account = &mut ctx.accounts.user_faucet_account;
    user_faucet_account.owner = ctx.accounts.owner.key();
    user_faucet_account.last_claim_time = 0;
    user_faucet_account.claims_today = 0;
    user_faucet_account.last_claim_day = 0;
    user_faucet_account.total_claims = 0;
    user_faucet_account.bump = ctx.bumps.user_faucet_account;

    msg!("User faucet account initialized for {}", user_faucet_account.owner);
    Ok(())
}

pub fn claim_tokens_handler(ctx: Context<ClaimTokens>) -> Result<()> {
    let user_faucet_account = &mut ctx.accounts.user_faucet_account;
    let faucet_config = &ctx.accounts.faucet_config;
    let clock = Clock::get()?;

    // Check cooldown period
    let time_since_last_claim = clock.unix_timestamp - user_faucet_account.last_claim_time;
    require!(
        time_since_last_claim >= faucet_config.cooldown_period,
        FaucetError::CooldownNotMet
    );

    // Check daily claim limit
    let current_day = clock.unix_timestamp / 86400;
    if current_day > user_faucet_account.last_claim_day {
        // New day, reset counter
        user_faucet_account.claims_today = 0;
        user_faucet_account.last_claim_day = current_day;
    }

    require!(
        user_faucet_account.claims_today < faucet_config.max_claims_per_day,
        FaucetError::DailyLimitReached
    );

    // Mint tokens to user
    let seeds = &[
        b"faucet",
        faucet_config.token_mint.as_ref(),
        &[faucet_config.bump],
    ];
    let signer = &[&seeds[..]];

    let cpi_accounts = MintTo {
        mint: ctx.accounts.token_mint.to_account_info(),
        to: ctx.accounts.user_token_account.to_account_info(),
        authority: ctx.accounts.faucet_config.to_account_info(),
    };
    let cpi_program = ctx.accounts.token_program.to_account_info();
    let cpi_ctx = CpiContext::new_with_signer(cpi_program, cpi_accounts, signer);
    token::mint_to(cpi_ctx, faucet_config.amount_per_claim)?;

    // Update user stats
    user_faucet_account.last_claim_time = clock.unix_timestamp;
    user_faucet_account.claims_today += 1;
    user_faucet_account.total_claims += 1;

    msg!("Claimed {} tokens", faucet_config.amount_per_claim);
    Ok(())
}

#[error_code]
pub enum FaucetError {
    #[msg("Cooldown period has not passed")]
    CooldownNotMet,

    #[msg("Daily claim limit reached")]
    DailyLimitReached,
}
