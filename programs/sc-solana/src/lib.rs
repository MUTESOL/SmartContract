use anchor_lang::prelude::*;

declare_id!("4Ho2aKGXYt4ZyS6qpkxy2xpYpbWJGDQq4grrcnLpJnNR");

#[program]
pub mod sc_solana {
    use super::*;

    pub fn initialize(ctx: Context<Initialize>) -> Result<()> {
        msg!("Greetings from: {:?}", ctx.program_id);
        Ok(())
    }
}

#[derive(Accounts)]
pub struct Initialize {}
